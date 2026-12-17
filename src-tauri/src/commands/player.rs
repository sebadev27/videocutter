// === commands/player.rs: comandos del visor híbrido de vista previa ===
//
// Soporta dos mecanismos coordinados desde el frontend:
//   1) `allow_preview_file`: autoriza dinámicamente un único archivo en el
//      `assetProtocol` de Tauri para que `<video>` pueda reproducirlo vía
//      `convertFileSrc(path)` con soporte HTTP Range (seeking instantáneo).
//   2) `extract_frame`: fallback ligero con el `ffmpeg.exe` empaquetado para
//      contenedores/códecs que WebView2 no reproduce (TS, MKV/HEVC/AC3, AVI…).
//      Devuelve los bytes JPEG en crudo vía `tauri::ipc::Response` (sin base64)
//      y cancela cualquier extracción previa aún en curso.

use std::path::Path;

use tauri::Manager;

use crate::commands::jobs::{resolve_ffmpeg, AppState};
use crate::error::{AppError, AppResult};
use crate::ffmpeg::frame;

/// Autoriza el archivo `path` en el scope del protocolo `asset` de Tauri
/// para reproducirlo en el elemento HTML5 `<video>`.
#[tauri::command]
pub fn allow_preview_file(app: tauri::AppHandle, path: String) -> AppResult<()> {
    let file = Path::new(&path);
    if !file.is_file() {
        return Err(AppError::Other(format!("El archivo no existe: {path}")));
    }
    app.asset_protocol_scope()
        .allow_file(file)
        .map_err(|e| AppError::Other(format!("No se pudo habilitar acceso al video: {e}")))?;
    Ok(())
}

/// Extrae un fotograma JPEG en `time_ms` (cancelando cualquier petición previa).
/// Si la tarea es cancelada porque el usuario siguió moviendo la barra, devuelve
/// una respuesta vacía (`Vec::new()`) para que el frontend la ignore sin error.
#[tauri::command]
pub async fn extract_frame(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    path: String,
    time_ms: u64,
    max_width: Option<u32>,
) -> AppResult<tauri::ipc::Response> {
    if !Path::new(&path).is_file() {
        return Err(AppError::Other(format!("El archivo no existe: {path}")));
    }
    let ffmpeg = resolve_ffmpeg(&app);
    let width = max_width.unwrap_or(960);
    let handle = tokio::spawn(async move {
        frame::extract_frame_jpeg(&ffmpeg, &path, time_ms, width).await
    });
    state.replace_frame_task(handle.abort_handle());
    match handle.await {
        Ok(Ok(bytes)) => Ok(tauri::ipc::Response::new(bytes)),
        Ok(Err(e)) => Err(e),
        // Cancelada por una petición más reciente: devolvemos buffer vacío sin error.
        Err(_) => Ok(tauri::ipc::Response::new(Vec::new())),
    }
}
