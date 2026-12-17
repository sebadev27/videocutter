// === commands/convert.rs: reenvolver (remux) de contenedor ===
//
// Dos comandos:
//   - remux_preview: analiza el input y devuelve qué se haría con cada stream
//     (copiar/transcodificar/dropear) para que el frontend lo muestre ANTES de
//     confirmar. No ejecuta nada.
//   - remux_run: reanaliza, construye el report, encola un Job::Remux y arranca
//     el worker. El frontend confirma tras ver el preview.
//
// Reanalizar en remux_run es barato (un ffprobe) y evita round-trip del report.

use serde::Serialize;

use crate::commands::ffprobe::resolve_ffprobe;
use crate::commands::jobs::{resolve_ffmpeg, validate_output_dir, AppState, QueuedJob};
use crate::error::AppResult;
use crate::ffmpeg::{command_builder, compat, probe};
use crate::jobs::queue::Job;

/// Vista de un stream para el preview (serializada al frontend).
#[derive(Serialize)]
pub struct StreamActionView {
    pub index: u32,
    pub codec_type: String,
    pub codec_name: String,
    /// "copy" | "transcode:<codec>" | "drop"
    pub action: String,
}

/// Preview del remux: ruta de salida prevista + acciones por stream + banderas.
#[derive(Serialize)]
pub struct RemuxPreview {
    pub output_path: String,
    pub all_copy: bool,
    pub needs_video_reencode: bool,
    pub streams: Vec<StreamActionView>,
}

/// Devuelve un preview de qué ocurriría al reenvolver `input` a `target_ext`.
/// No ejecuta ffmpeg y no escanea keyframes (solo metadatos de streams).
#[tauri::command]
pub async fn remux_preview(
    app: tauri::AppHandle,
    input: String,
    target_ext: String,
    output_dir: Option<String>,
) -> AppResult<RemuxPreview> {
    let ext = target_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let out_dir = validate_output_dir(output_dir.as_deref())?;
    let ffprobe = resolve_ffprobe(&app);
    let info = probe::analyze_metadata(&input, &ffprobe).await?;
    let report = compat::CompatReport::for_target(&info, &ext);
    let output_path = command_builder::build_remux_output_path(&input, &ext, out_dir.as_deref());

    let streams = info
        .streams
        .iter()
        .zip(report.actions.iter())
        .map(|(s, (_, action))| StreamActionView {
            index: s.index,
            codec_type: s.codec_type.clone(),
            codec_name: s.codec_name.clone(),
            action: match action {
                compat::Action::Copy => "copy".into(),
                compat::Action::Transcode(c) => format!("transcode:{c}"),
                compat::Action::Drop => "drop".into(),
            },
        })
        .collect();

    Ok(RemuxPreview {
        output_path,
        all_copy: report.all_copy,
        needs_video_reencode: report.needs_video_reencode,
        streams,
    })
}

/// Ejecuta el remux de `input` a `target_ext`. Reanaliza solo metadatos,
/// encola un Job::Remux en el worker secuencial y devuelve `QueuedJob`
/// (`job_id` + ruta de salida prevista).
#[tauri::command]
pub async fn remux_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    input: String,
    target_ext: String,
    output_dir: Option<String>,
) -> AppResult<QueuedJob> {
    let ext = target_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let out_dir = validate_output_dir(output_dir.as_deref())?;
    let ffprobe = resolve_ffprobe(&app);
    let info = probe::analyze_metadata(&input, &ffprobe).await?;
    let report = compat::CompatReport::for_target(&info, &ext);
    let output = command_builder::build_remux_output_path(&input, &ext, out_dir.as_deref());
    let job_id = state.next_id();
    let batch_gen = state.current_batch_gen();

    let ffmpeg = resolve_ffmpeg(&app);
    state.submit(
        &app,
        &ffmpeg,
        Job::Remux {
            job_id,
            batch_gen,
            input: input.clone(),
            output: output.clone(),
            duration_ms: info.duration_ms,
            report,
        },
    )?;

    Ok(QueuedJob { job_id, output })
}
