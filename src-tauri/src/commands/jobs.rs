// === commands/jobs.rs: comando de corte + worker secuencial sobre canal mpsc ===
//
// Usa un canal `tokio::sync::mpsc::unbounded_channel` con un único worker
// persistente que consume trabajos FIFO sin condiciones de carrera.
// Cada trabajo recibe un `job_id` único y notifica su finalización con eventos
// "cut-done" / "cut-error".

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{Emitter, Manager};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crate::error::{AppError, AppResult};
use crate::ffmpeg::{command_builder, compat, runner};
use crate::jobs::queue::Job;
use crate::models::{ExportProfile, Segment};

/// Estado compartido de la aplicación, inyectado por Tauri vía `.manage()`.
#[derive(Default)]
pub struct AppState {
    next_job_id: AtomicU64,
    worker_tx: Mutex<Option<mpsc::UnboundedSender<Job>>>,
    /// Ruta de archivo pasada como argumento al iniciar la app (p.ej. al
    /// arrastrar un video sobre `VideoCutter.exe` o usar "Abrir con").
    initial_file: Mutex<Option<String>>,
    /// Handle del escaneo de keyframes activo (si hay uno) para cancelarlo al
    /// cargar otro video y no desperdiciar disco/CPU.
    keyframes_abort: Mutex<Option<AbortHandle>>,
}

impl AppState {
    pub fn with_initial_file(initial_file: Option<String>) -> Self {
        Self {
            next_job_id: AtomicU64::new(0),
            worker_tx: Mutex::new(None),
            initial_file: Mutex::new(initial_file),
            keyframes_abort: Mutex::new(None),
        }
    }

    /// Reemplaza el handle del escaneo de keyframes activo, abortando el anterior.
    pub(crate) fn replace_keyframes_task(&self, new_handle: AbortHandle) {
        if let Ok(mut slot) = self.keyframes_abort.lock() {
            if let Some(prev) = slot.replace(new_handle) {
                prev.abort();
            }
        }
    }

    /// Genera un identificador único monotónico (> 0) para cada trabajo.
    pub(crate) fn next_id(&self) -> u64 {
        self.next_job_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Encola un trabajo en el worker persistente (arrancándolo si aún no existe
    /// o si el canal se cerró inesperadamente). Sin condición de carrera.
    pub(crate) fn submit(&self, app: &tauri::AppHandle, ffmpeg: &str, job: Job) -> AppResult<()> {
        let mut guard = self
            .worker_tx
            .lock()
            .map_err(|e| AppError::Other(format!("Mutex envenenado: {e}")))?;

        let needs_spawn = match guard.as_ref() {
            Some(tx) => tx.is_closed(),
            None => true,
        };
        if needs_spawn {
            let (tx, rx) = mpsc::unbounded_channel::<Job>();
            let app2 = app.clone();
            let ffmpeg2 = ffmpeg.to_string();
            tauri::async_runtime::spawn(async move {
                worker_loop(rx, app2, ffmpeg2).await;
            });
            *guard = Some(tx);
        }

        guard
            .as_ref()
            .expect("worker_tx inicializado")
            .send(job)
            .map_err(|_| AppError::Other("No se pudo enviar el trabajo al worker.".into()))
    }
}

/// Respuesta al encolar un trabajo: ID único + ruta de salida asignada.
#[derive(Serialize, Clone)]
pub struct QueuedJob {
    pub job_id: u64,
    pub output: String,
}

/// Evento de error, serializado a JSON para el frontend.
#[derive(Serialize, Clone)]
pub struct CutErrorEvent {
    pub job_id: u64,
    pub output: String,
    pub error: String,
}

/// Evento de progreso en vivo emitido durante el procesamiento de ffmpeg.
#[derive(Serialize, Clone)]
pub struct CutProgressEvent {
    pub job_id: u64,
    pub percent: f64,
    pub time_ms: u64,
    pub speed: f64,
}

/// Evento de éxito: ID + ruta de salida + tamaño real del archivo generado (bytes).
#[derive(Serialize, Clone)]
pub struct CutDoneEvent {
    pub job_id: u64,
    pub output: String,
    pub size_bytes: u64,
}

/// Devuelve (y consume) la ruta del video pasada al iniciar la aplicación
/// (arrastrar sobre el `.exe` o "Abrir con"). Devuelve `None` si no hubo archivo.
#[tauri::command]
pub fn take_initial_file(state: tauri::State<'_, AppState>) -> Option<String> {
    state.initial_file.lock().ok().and_then(|mut slot| slot.take())
}

/// Corta todos los `segments` de `input`. Si `output_container` es None o
/// coincide (case-insensitive) con el contenedor del input, corta con `-c copy`
/// preservando el contenedor. Si difiere, aplica remux por stream según un
/// `CompatReport`. Devuelve los trabajos encolados (`job_id` + `output`) en orden.
#[tauri::command]
pub async fn cut_segments(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    input: String,
    segments: Vec<Segment>,
    output_container: Option<String>,
) -> AppResult<Vec<QueuedJob>> {
    if segments.is_empty() {
        return Err(AppError::Other("No hay segmentos para cortar.".into()));
    }
    for (i, seg) in segments.iter().enumerate() {
        if seg.start_ms >= seg.end_ms {
            return Err(AppError::Other(format!(
                "Segmento #{} inválido: el inicio debe ser menor que el fin.",
                i + 1
            )));
        }
    }

    let ffmpeg = resolve_ffmpeg(&app);

    // Determina la extensión de salida normalizada a minúsculas y si hay cambio.
    let input_ext = std::path::Path::new(&input)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let (out_ext, changed) = match output_container
        .as_deref()
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
    {
        Some(c) if !c.is_empty() && c != input_ext => (c, true),
        _ => (input_ext.clone(), false),
    };

    // Si hay cambio de contenedor, analizamos solo metadatos (sin escanear keyframes).
    let report: Option<compat::CompatReport> = if changed {
        let ffprobe = crate::commands::ffprobe::resolve_ffprobe(&app);
        let info = crate::ffmpeg::probe::analyze_metadata(&input, &ffprobe).await?;
        Some(compat::CompatReport::for_target(&info, &out_ext))
    } else {
        None
    };

    // Si el report es all_copy, vale `-c copy` con la nueva extensión.
    // Solo usamos el report per-stream si hay streams que transcodificar o dropear.
    let report_for_jobs = report.filter(|r| !r.all_copy);

    let mut used_outputs: HashSet<String> = HashSet::with_capacity(segments.len());
    let mut queued = Vec::with_capacity(segments.len());
    for (i, seg) in segments.iter().enumerate() {
        let out = command_builder::build_unique_output_path_with_ext(
            &input,
            seg,
            i,
            &out_ext,
            &mut used_outputs,
        );
        let job_id = state.next_id();
        state.submit(
            &app,
            &ffmpeg,
            Job::Cut {
                job_id,
                input: input.clone(),
                output: out.clone(),
                segment: seg.clone(),
                profile: ExportProfile::Copy,
                report: report_for_jobs.clone(),
            },
        )?;
        queued.push(QueuedJob {
            job_id,
            output: out,
        });
    }

    Ok(queued)
}

/// Worker secuencial: recibe trabajos por el canal uno a uno, lanza ffmpeg y
/// emite eventos al frontend.
async fn worker_loop(
    mut rx: mpsc::UnboundedReceiver<Job>,
    app: tauri::AppHandle,
    ffmpeg: String,
) {
    while let Some(job) = rx.recv().await {
        let (job_id, output, total_ms, args) = match job {
            Job::Cut {
                job_id,
                input,
                output,
                segment,
                profile,
                report,
            } => {
                let dur = segment.duration_ms();
                let a = match report {
                    Some(r) => command_builder::build_cut_remux_args(&input, &output, &segment, &r),
                    None => command_builder::build_cut_args(&input, &output, &segment, &profile),
                };
                (job_id, output, dur, a)
            }
            Job::Remux {
                job_id,
                input,
                output,
                duration_ms,
                report,
            } => {
                let a = command_builder::build_remux_args(&input, &output, &report);
                (job_id, output, duration_ms, a)
            }
        };

        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let mut last_pct: f64 = -1.0;

        let res = runner::run_ffmpeg_with_progress(&ffmpeg, args, |p| {
            let pct = p.percent(total_ms);
            let now = Instant::now();
            if now.duration_since(last_emit) >= Duration::from_millis(120)
                || (pct - last_pct).abs() >= 1.0
            {
                last_emit = now;
                last_pct = pct;
                let _ = app.emit(
                    "cut-progress",
                    CutProgressEvent {
                        job_id,
                        percent: pct,
                        time_ms: p.time_ms,
                        speed: p.speed,
                    },
                );
            }
        })
        .await;

        match res {
            Ok(()) => {
                let size_bytes = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
                let _ = app.emit(
                    "cut-done",
                    CutDoneEvent {
                        job_id,
                        output,
                        size_bytes,
                    },
                );
            }
            Err(e) => {
                let _ = app.emit(
                    "cut-error",
                    CutErrorEvent {
                        job_id,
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
