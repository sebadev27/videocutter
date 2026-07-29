// === commands/ffprobe.rs: comando IPC que analiza un video ===
//
// CONCEPTO RUST: inyección de `AppHandle` en comandos.
// Tauri puede inyectar automáticamente `tauri::AppHandle` (y otros tipos como
// `State`) en cualquier comando: basta con añadir el parámetro. Lo usamos para
// resolver la ruta del binario ffprobe empaquetado dentro del bundle.

use crate::error::AppResult;
use crate::ffmpeg::probe;
use crate::models::VideoInfo;
use tauri::Manager;

/// Analiza `path` con ffprobe y devuelve la información del video.
/// Invocable desde el frontend: `await invoke('analyze_video', { path })`.
#[tauri::command]
pub async fn analyze_video(app: tauri::AppHandle, path: String) -> AppResult<VideoInfo> {
    let ffprobe = resolve_ffprobe(&app);
    probe::analyze(&path, &ffprobe).await
}

/// Resuelve la ruta a `ffprobe.exe`:
/// 1) Empaquetado en `resource_dir()` (release).
/// 2) Carpeta de desarrollo (baked con `env!` al compilar).
/// 3) Fallback al nombre `ffprobe` (buscado en PATH).
pub(crate) fn resolve_ffprobe(app: &tauri::AppHandle) -> String {
    // 1) Release: dentro del bundle, los resources se copian a resource_dir().
    if let Ok(rd) = app.path().resource_dir() {
        for cand in [rd.join("ffprobe.exe"), rd.join("resources").join("ffprobe.exe")] {
            if cand.exists() {
                return cand.to_string_lossy().into_owned();
            }
        }
    }
    // 2) Dev: src-tauri/resources/ffprobe.exe (ruta baked en tiempo de compilación).
    let dev = format!("{}/resources/ffprobe.exe", env!("CARGO_MANIFEST_DIR"));
    if std::path::Path::new(&dev).exists() {
        return dev;
    }
    // 3) Fallback: ffprobe en el PATH del sistema.
    "ffprobe".to_string()
}
