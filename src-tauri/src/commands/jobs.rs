// === commands/jobs.rs: comando de corte + worker de la cola ===
//
// CONCEPTO RUST: tarea en background con `tauri::async_runtime::spawn` y
// eventos vía `app.emit`. El comando `cut_segments` devuelve enseguida (no
// bloquea la GUI); un worker drena la cola secuencialmente y notifica al
// frontend con eventos "cut-done" / "cut-error".
//
// El worker es compartido por cortes y remux: ambos encolan `Job` y llaman a
// `ensure_worker` para arrancarlo si no estaba corriendo.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager};

use crate::error::AppResult;
use crate::ffmpeg::{command_builder, compat, runner};
use crate::jobs::queue::{Job, JobQueue};
use crate::models::{ExportProfile, Segment};

/// Estado compartido de la aplicación, inyectado por Tauri vía `.manage()`.
#[derive(Default)]
pub struct AppState {
    pub queue: JobQueue,
    /// `AtomicBool` (dentro de `Arc` para compartirlo con el worker) que evita
    /// lanzar varios workers a la vez.
    pub worker_running: Arc<AtomicBool>,
}

/// Evento de error, serializado a JSON para el frontend.
#[derive(Serialize, Clone)]
pub struct CutErrorEvent {
    pub output: String,
    pub error: String,
}

/// Corta todos los `segments` de `input`. Si `output_container` es None o
/// coincide con el contenedor del input, corta con `-c copy` preservando el
/// contenedor. Si difiere, aplica remux por stream (copia lo compatible,
/// transcodifica lo incompatible) según un `CompatReport` construido vía
/// ffprobe. Devuelve las rutas de salida en orden.
#[tauri::command]
pub async fn cut_segments(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    input: String,
    segments: Vec<Segment>,
    output_container: Option<String>,
) -> AppResult<Vec<String>> {
    if segments.is_empty() {
        return Err(crate::error::AppError::Other(
            "No hay segmentos para cortar.".into(),
        ));
    }

    let ffmpeg = resolve_ffmpeg(&app);

    // Determina la extensión de salida y si hay cambio de contenedor.
    let input_ext = std::path::Path::new(&input)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4")
        .to_string();
    let (out_ext, changed) = match &output_container {
        Some(c) if !c.is_empty() && c != &input_ext => (c.clone(), true),
        _ => (input_ext.clone(), false),
    };

    // Si hay cambio de contenedor, analizamos una vez el input y construimos
    // el report de compatibilidad para el destino.
    let report: Option<compat::CompatReport> = if changed {
        let ffprobe = crate::commands::ffprobe::resolve_ffprobe(&app);
        let info = crate::ffmpeg::probe::analyze(&input, &ffprobe).await?;
        Some(compat::CompatReport::for_target(&info, &out_ext))
    } else {
        None
    };

    // Si el report es all_copy, no hace falta remux per-stream: vale `-c copy`
    // con la nueva extensión. Solo usamos el report si tiene streams incompatibles.
    let report_for_jobs = report.filter(|r| !r.all_copy);

    let mut outputs = Vec::with_capacity(segments.len());
    for (i, seg) in segments.iter().enumerate() {
        let out = command_builder::build_output_path_with_ext(&input, seg, i, &out_ext);
        state.queue.enqueue(Job::Cut {
            input: input.clone(),
            output: out.clone(),
            segment: seg.clone(),
            profile: ExportProfile::Copy,
            report: report_for_jobs.clone(),
        })?;
        outputs.push(out);
    }

    ensure_worker(&app, &state, &ffmpeg);
    Ok(outputs)
}

/// Arranca el worker si no hay uno corriendo ya. `compare_exchange` atómico:
/// si `worker_running` era false, lo pone true y devuelve Ok → lanzamos.
/// Compartido por `cut_segments` y `remux_run` (en commands/convert.rs).
pub(crate) fn ensure_worker(app: &tauri::AppHandle, state: &AppState, ffmpeg: &str) {
    if state
        .worker_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let queue = state.queue.clone();
        let running = state.worker_running.clone();
        let app2 = app.clone();
        let ffmpeg2 = ffmpeg.to_string();
        tauri::async_runtime::spawn(async move {
            drain_queue(queue, app2, ffmpeg2).await;
            running.store(false, Ordering::SeqCst);
        });
    }
}

/// Drena la cola: saca jobs uno a uno, lanza ffmpeg, emite eventos.
/// Maneja `Job::Cut` (con build_cut_args) y `Job::Remux` (con build_remux_args).
async fn drain_queue(queue: JobQueue, app: tauri::AppHandle, ffmpeg: String) {
    while let Some(job) = queue.pop() {
        let (output, args) = match job {
            Job::Cut {
                input,
                output,
                segment,
                profile,
                report,
            } => {
                let a = match report {
                    Some(r) => command_builder::build_cut_remux_args(&input, &output, &segment, &r),
                    None => command_builder::build_cut_args(&input, &output, &segment, &profile),
                };
                (output, a)
            }
            Job::Remux {
                input,
                output,
                report,
            } => {
                let a = command_builder::build_remux_args(&input, &output, &report);
                (output, a)
            }
        };
        match runner::run_ffmpeg(&ffmpeg, args).await {
            Ok(()) => {
                let _ = app.emit("cut-done", output.clone());
            }
            Err(e) => {
                let _ = app.emit(
                    "cut-error",
                    CutErrorEvent {
                        output,
                        error: e.to_string(),
                    },
                );
            }
        }
    }
}

/// Resuelve la ruta a `ffmpeg.exe` empaquetado (resource_dir → dev → PATH).
/// Pública a nivel crate para que `commands::convert` la reutilice.
pub(crate) fn resolve_ffmpeg(app: &tauri::AppHandle) -> String {
    if let Ok(rd) = app.path().resource_dir() {
        for cand in [rd.join("ffmpeg.exe"), rd.join("resources").join("ffmpeg.exe")] {
            if cand.exists() {
                return cand.to_string_lossy().into_owned();
            }
        }
    }
    let dev = format!("{}/resources/ffmpeg.exe", env!("CARGO_MANIFEST_DIR"));
    if std::path::Path::new(&dev).exists() {
        return dev;
    }
    "ffmpeg".to_string()
}
