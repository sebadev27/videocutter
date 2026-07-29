// === commands/ffprobe.rs: análisis de archivos de video ===
//
// (Implementación real en la Fase 1: invoca ffprobe.exe empaquetado y parsea
// el JSON a `VideoInfo`.)
use crate::error::AppResult;
use crate::models::VideoInfo;

/// Analiza `path` con ffprobe y devuelve la información del contenedor/streams.
#[tauri::command]
pub async fn analyze_video(path: String) -> AppResult<VideoInfo> {
    // Stub temporal para que compile. La Fase 1 lo implementará.
    Ok(VideoInfo {
        path,
        duration_ms: 0,
        container: String::new(),
        streams: vec![],
        keyframes_ms: vec![],
    })
}
