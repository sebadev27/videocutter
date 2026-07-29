// === commands/jobs.rs: comando de corte + worker de la cola ===
//
// CONCEPTO RUST: tarea en background con `tauri::async_runtime::spawn` y
// eventos vía `app.emit`. El comando `cut_segments` devuelve enseguida (no
// bloquea la GUI); un worker drena la cola secuencialmente y notifica al
// frontend con eventos "cut-done" / "cut-error".

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager};

use crate::error::AppResult;
use crate::ffmpeg::{command_builder, runner};
use crate::jobs::queue::{CutJob, JobQueue};
use crate::models::{ExportProfile, Segment};

/// Estado compartido de la aplicación, inyectado por Tauri vía `.manage()`.
#[derive(Default)]
pub struct AppState {
    pub queue: JobQueue,
    /// `AtomicBool` (dentro de `Arc` para compartirlo con el worker) que evita
    /// lanzar varios workers a la vez.
    pub worker_running: Arc<AtomicBool>,
}

/// Evento de error de corte, serializado a JSON para el frontend.
#[derive(Serialize, Clone)]
struct CutErrorEvent {
    output: String,
    error: String,
}

/// Corta todos los `segments` de `input` sin recodificar (perfil Copy).
/// Resuelve las rutas de salida, encola los trabajos y arranca el worker
/// (si no está ya corriendo). Devuelve las rutas de salida en orden para
/// que el frontend pueda跟踪 cada una.
#[tauri::command]
pub async fn cut_segments(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    input: String,
    segments: Vec<Segment>,
) -> AppResult<Vec<String>> {
    if segments.is_empty() {
        return Err(crate::error::AppError::Other(
            "No hay segmentos para cortar.".into(),
        ));
    }

    let ffmpeg = resolve_ffmpeg(&app);

    // Resuelve rutas de salida y encola (perfil Copy = sin recodificar).
    let mut outputs = Vec::with_capacity(segments.len());
    for (i, seg) in segments.iter().enumerate() {
        let out = command_builder::build_output_path(&input, seg, i);
        state.queue.enqueue(CutJob {
            input: input.clone(),
            output: out.clone(),
            segment: seg.clone(),
            profile: ExportProfile::Copy,
        })?;
        outputs.push(out);
    }

    // Arranca el worker si no hay uno corriendo ya.
    // `compare_exchange` atómicamente: si era false, lo pone true y devuelve Ok.
    if state
        .worker_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let queue = state.queue.clone();
        let running = state.worker_running.clone();
        let app2 = app.clone();
        let ffmpeg2 = ffmpeg.clone();
        tauri::async_runtime::spawn(async move {
            drain_queue(queue, app2, ffmpeg2).await;
            // Worker terminado: libera el guard.
            running.store(false, Ordering::SeqCst);
        });
    }

    Ok(outputs)
}

/// Drena la cola: saca jobs uno a uno, lanza ffmpeg, emite eventos.
/// Si la cola está vacía al intentar sacar, el worker termina.
async fn drain_queue(queue: JobQueue, app: tauri::AppHandle, ffmpeg: String) {
    while let Some(job) = queue.pop() {
        let args = command_builder::build_cut_args(
            &job.input,
            &job.output,
            &job.segment,
            &job.profile,
        );
        match runner::run_ffmpeg(&ffmpeg, args).await {
            Ok(()) => {
                // `emit` envía un evento al frontend; el payload debe ser Serialize+Clone.
                let _ = app.emit("cut-done", job.output.clone());
            }
            Err(e) => {
                let _ = app.emit(
                    "cut-error",
                    CutErrorEvent {
                        output: job.output,
                        error: e.to_string(),
                    },
                );
            }
        }
    }
}

/// Resuelve la ruta a `ffmpeg.exe` empaquetado (igual que ffprobe pero para
/// el codificador). Devuelve "ffmpeg" (PATH) como fallback.
fn resolve_ffmpeg(app: &tauri::AppHandle) -> String {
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
