// === commands/jobs.rs: corte, unión, cancelación y worker secuencial mpsc ===
//
// Usa un canal `tokio::sync::mpsc::unbounded_channel` con un único worker
// persistente que consume trabajos FIFO sin condiciones de carrera.
// Cada trabajo lleva `job_id` único y `batch_gen` para soportar cancelación
// inmediata, notificando vía "cut-progress" / "cut-done" / "cut-error" / "cut-cancelled".

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{Emitter, Manager};
use tokio::sync::{mpsc, Notify};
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
    /// Handle de la extracción de fotograma activa del visor (modo fallback FFmpeg),
    /// para abortarla inmediatamente cuando el usuario sigue arrastrando la barra.
    frame_abort: Mutex<Option<AbortHandle>>,
    /// Generación de cancelación: al incrementarse, mata el ffmpeg activo y
    /// descarta los trabajos pendientes de generaciones anteriores.
    cancel_gen: Arc<AtomicU64>,
    cancel_notify: Arc<Notify>,
}

impl AppState {
    pub fn with_initial_file(initial_file: Option<String>) -> Self {
        Self {
            next_job_id: AtomicU64::new(0),
            worker_tx: Mutex::new(None),
            initial_file: Mutex::new(initial_file),
            keyframes_abort: Mutex::new(None),
            frame_abort: Mutex::new(None),
            cancel_gen: Arc::new(AtomicU64::new(0)),
            cancel_notify: Arc::new(Notify::new()),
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

    /// Reemplaza el handle de extracción de fotograma activo, abortando el anterior.
    pub(crate) fn replace_frame_task(&self, new_handle: AbortHandle) {
        if let Ok(mut slot) = self.frame_abort.lock() {
            if let Some(prev) = slot.replace(new_handle) {
                prev.abort();
            }
        }
    }

    /// Genera un identificador único monotónico (> 0) para cada trabajo.
    pub(crate) fn next_id(&self) -> u64 {
        self.next_job_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Generación actual del lote para etiquetar trabajos recién encolados.
    pub(crate) fn current_batch_gen(&self) -> u64 {
        self.cancel_gen.load(Ordering::SeqCst)
    }

    /// Cancela el trabajo activo y cualquier trabajo encolado pendiente.
    pub(crate) fn cancel_all(&self) {
        self.cancel_gen.fetch_add(1, Ordering::SeqCst);
        self.cancel_notify.notify_waiters();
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
            let cancel_gen = self.cancel_gen.clone();
            let cancel_notify = self.cancel_notify.clone();
            tauri::async_runtime::spawn(async move {
                worker_loop(rx, app2, ffmpeg2, cancel_gen, cancel_notify).await;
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

/// Evento emitido cuando un trabajo fue cancelado por el usuario.
#[derive(Serialize, Clone)]
pub struct CutCancelledEvent {
    pub job_id: u64,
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

/// Cancela el trabajo de FFmpeg en curso y cualquier otro trabajo pendiente en la cola.
#[tauri::command]
pub fn cancel_jobs(state: tauri::State<'_, AppState>) {
    state.cancel_all();
}

/// Valida la carpeta de salida opcional: si se especifica, debe existir como directorio.
pub(crate) fn validate_output_dir(output_dir: Option<&str>) -> AppResult<Option<String>> {
    let trimmed = output_dir.map(str::trim).filter(|s| !s.is_empty());
    if let Some(dir) = trimmed {
        if !std::path::Path::new(dir).is_dir() {
            return Err(AppError::Other(format!(
                "La carpeta de salida no existe: {dir}"
            )));
        }
        return Ok(Some(dir.to_string()));
    }
    Ok(None)
}

/// Valida segmentos y resuelve extensión destino + CompatReport opcional.
async fn prepare_container(
    app: &tauri::AppHandle,
    input: &str,
    segments: &[Segment],
    output_container: Option<&str>,
) -> AppResult<(String, Option<compat::CompatReport>)> {
    if segments.is_empty() {
        return Err(AppError::Other("No hay segmentos para procesar.".into()));
    }
    for (i, seg) in segments.iter().enumerate() {
        if seg.start_ms >= seg.end_ms {
            return Err(AppError::Other(format!(
                "Segmento #{} inválido: el inicio debe ser menor que el fin.",
                i + 1
            )));
        }
    }

    let input_ext = std::path::Path::new(input)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let (out_ext, changed) = match output_container
        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
    {
        Some(c) if !c.is_empty() && c != input_ext => (c, true),
        _ => (input_ext, false),
    };

    let report: Option<compat::CompatReport> = if changed {
        let ffprobe = crate::commands::ffprobe::resolve_ffprobe(app);
        let info = crate::ffmpeg::probe::analyze_metadata(input, &ffprobe).await?;
        Some(compat::CompatReport::for_target(&info, &out_ext))
    } else {
        None
    };

    Ok((out_ext, report.filter(|r| !r.all_copy)))
}

/// Corta todos los `segments` de `input` en archivos separados.
#[tauri::command]
pub async fn cut_segments(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    input: String,
    segments: Vec<Segment>,
    output_container: Option<String>,
    output_dir: Option<String>,
) -> AppResult<Vec<QueuedJob>> {
    let out_dir = validate_output_dir(output_dir.as_deref())?;
    let (out_ext, report_for_jobs) =
        prepare_container(&app, &input, &segments, output_container.as_deref()).await?;

    let ffmpeg = resolve_ffmpeg(&app);
    let batch_gen = state.current_batch_gen();

    let mut used_outputs: HashSet<String> = HashSet::with_capacity(segments.len());
    let mut queued = Vec::with_capacity(segments.len());
    for (i, seg) in segments.iter().enumerate() {
        let out = command_builder::build_unique_output_path_with_ext(
            &input,
            seg,
            i,
            &out_ext,
            out_dir.as_deref(),
            &mut used_outputs,
        );
        let job_id = state.next_id();
        state.submit(
            &app,
            &ffmpeg,
            Job::Cut {
                job_id,
                batch_gen,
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

/// Corta todos los `segments` y los une sin recodificar (`-f concat -c copy`)
/// en un único archivo `{stem}_unido.{ext}`.
#[tauri::command]
pub async fn merge_segments(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    input: String,
    segments: Vec<Segment>,
    output_container: Option<String>,
    output_dir: Option<String>,
) -> AppResult<QueuedJob> {
    let out_dir = validate_output_dir(output_dir.as_deref())?;
    let (out_ext, report_for_jobs) =
        prepare_container(&app, &input, &segments, output_container.as_deref()).await?;

    let output = command_builder::build_merge_output_path(&input, &out_ext, out_dir.as_deref());
    let job_id = state.next_id();
    let batch_gen = state.current_batch_gen();
    let ffmpeg = resolve_ffmpeg(&app);

    state.submit(
        &app,
        &ffmpeg,
        Job::Merge {
            job_id,
            batch_gen,
            input,
            output: output.clone(),
            out_ext,
            segments,
            report: report_for_jobs,
        },
    )?;

    Ok(QueuedJob { job_id, output })
}

/// Worker secuencial: recibe trabajos por el canal uno a uno, lanza ffmpeg con
/// soporte de progreso y cancelación, y emite eventos al frontend.
async fn worker_loop(
    mut rx: mpsc::UnboundedReceiver<Job>,
    app: tauri::AppHandle,
    ffmpeg: String,
    cancel_gen: Arc<AtomicU64>,
    cancel_notify: Arc<Notify>,
) {
    while let Some(job) = rx.recv().await {
        let job_id = job.job_id();
        let batch_gen = job.batch_gen();
        if cancel_gen.load(Ordering::SeqCst) != batch_gen {
            let _ = app.emit("cut-cancelled", CutCancelledEvent { job_id });
            continue;
        }

        match job {
            Job::Cut {
                input,
                output,
                segment,
                profile,
                report,
                ..
            } => {
                let total_ms = segment.duration_ms();
                let args = match report {
                    Some(r) => command_builder::build_cut_remux_args(&input, &output, &segment, &r),
                    None => command_builder::build_cut_args(&input, &output, &segment, &profile),
                };
                run_single_job(
                    &app,
                    &ffmpeg,
                    job_id,
                    batch_gen,
                    output,
                    total_ms,
                    args,
                    &cancel_gen,
                    &cancel_notify,
                )
                .await;
            }
            Job::Remux {
                input,
                output,
                duration_ms,
                report,
                ..
            } => {
                let args = command_builder::build_remux_args(&input, &output, &report);
                run_single_job(
                    &app,
                    &ffmpeg,
                    job_id,
                    batch_gen,
                    output,
                    duration_ms,
                    args,
                    &cancel_gen,
                    &cancel_notify,
                )
                .await;
            }
            Job::Merge {
                input,
                output,
                out_ext,
                segments,
                report,
                ..
            } => {
                run_merge_job(
                    &app,
                    &ffmpeg,
                    job_id,
                    batch_gen,
                    &input,
                    output,
                    &out_ext,
                    &segments,
                    report.as_ref(),
                    &cancel_gen,
                    &cancel_notify,
                )
                .await;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_single_job(
    app: &tauri::AppHandle,
    ffmpeg: &str,
    job_id: u64,
    batch_gen: u64,
    output: String,
    total_ms: u64,
    args: Vec<String>,
    cancel_gen: &AtomicU64,
    cancel_notify: &Notify,
) {
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut last_pct: f64 = -1.0;

    let res = runner::run_ffmpeg_with_progress(
        ffmpeg,
        args,
        cancel_gen,
        batch_gen,
        cancel_notify,
        |p| {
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
        },
    )
    .await;

    emit_job_result(app, job_id, output, res);
}

#[allow(clippy::too_many_arguments)]
async fn run_merge_job(
    app: &tauri::AppHandle,
    ffmpeg: &str,
    job_id: u64,
    batch_gen: u64,
    input: &str,
    output: String,
    out_ext: &str,
    segments: &[Segment],
    report: Option<&compat::CompatReport>,
    cancel_gen: &AtomicU64,
    cancel_notify: &Notify,
) {
    let temp_dir =
        std::env::temp_dir().join(format!("videocutter_merge_{job_id}_{}", std::process::id()));
    let res = execute_merge_steps(
        app,
        ffmpeg,
        job_id,
        batch_gen,
        input,
        &output,
        out_ext,
        segments,
        report,
        &temp_dir,
        cancel_gen,
        cancel_notify,
    )
    .await;

    // Siempre limpia archivos temporales del merge.
    let _ = std::fs::remove_dir_all(&temp_dir);
    emit_job_result(app, job_id, output, res);
}

#[allow(clippy::too_many_arguments)]
async fn execute_merge_steps(
    app: &tauri::AppHandle,
    ffmpeg: &str,
    job_id: u64,
    batch_gen: u64,
    input: &str,
    output: &str,
    out_ext: &str,
    segments: &[Segment],
    report: Option<&compat::CompatReport>,
    temp_dir: &std::path::Path,
    cancel_gen: &AtomicU64,
    cancel_notify: &Notify,
) -> AppResult<()> {
    std::fs::create_dir_all(temp_dir)?;
    let total_ms: u64 = segments.iter().map(Segment::duration_ms).sum();
    let mut part_paths = Vec::with_capacity(segments.len());
    let mut done_ms: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    // Fase 1 (0%..85%): corta cada segmento en la carpeta temporal.
    for (i, seg) in segments.iter().enumerate() {
        let part_path = temp_dir
            .join(format!("part_{i:04}.{out_ext}"))
            .to_string_lossy()
            .into_owned();
        let args = match report {
            Some(r) => command_builder::build_cut_remux_args(input, &part_path, seg, r),
            None => command_builder::build_cut_args(input, &part_path, seg, &ExportProfile::Copy),
        };
        let seg_dur = seg.duration_ms();
        runner::run_ffmpeg_with_progress(
            ffmpeg,
            args,
            cancel_gen,
            batch_gen,
            cancel_notify,
            |p| {
                let now = Instant::now();
                if now.duration_since(last_emit) >= Duration::from_millis(120) {
                    last_emit = now;
                    let cur = done_ms.saturating_add(p.time_ms.min(seg_dur));
                    let pct = if total_ms > 0 {
                        ((cur as f64 / total_ms as f64) * 85.0).clamp(0.0, 85.0)
                    } else {
                        0.0
                    };
                    let _ = app.emit(
                        "cut-progress",
                        CutProgressEvent {
                            job_id,
                            percent: pct,
                            time_ms: cur,
                            speed: p.speed,
                        },
                    );
                }
            },
        )
        .await?;
        done_ms = done_ms.saturating_add(seg_dur);
        part_paths.push(part_path);
    }

    // Fase 2 (85%..100%): concatena todas las partes sin recodificar.
    let list_file = temp_dir.join("concat.txt");
    let list_content = command_builder::format_concat_list(&part_paths);
    std::fs::write(&list_file, list_content)?;
    let list_str = list_file.to_string_lossy().into_owned();
    let concat_args = command_builder::build_concat_args(&list_str, output);

    runner::run_ffmpeg_with_progress(
        ffmpeg,
        concat_args,
        cancel_gen,
        batch_gen,
        cancel_notify,
        |p| {
            let now = Instant::now();
            if now.duration_since(last_emit) >= Duration::from_millis(120) {
                last_emit = now;
                let ratio = if total_ms > 0 {
                    (p.time_ms as f64 / total_ms as f64).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let pct = 85.0 + ratio * 15.0;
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
        },
    )
    .await
}

fn emit_job_result(
    app: &tauri::AppHandle,
    job_id: u64,
    output: String,
    res: AppResult<()>,
) {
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
        Err(AppError::Cancelled) => {
            // Borra archivo parcial si quedó a medio escribir al cancelar.
            let _ = std::fs::remove_file(&output);
            let _ = app.emit("cut-cancelled", CutCancelledEvent { job_id });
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
