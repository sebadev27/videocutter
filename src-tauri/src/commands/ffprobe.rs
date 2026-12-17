// === commands/ffprobe.rs: comando IPC que analiza un video ===
//
// CONCEPTO RUST: inyección de `AppHandle` en comandos.
// Tauri puede inyectar automáticamente `tauri::AppHandle` (y otros tipos como
// `State`) en cualquier comando: basta con añadir el parámetro. Lo usamos para
// resolver la ruta del binario ffprobe empaquetado dentro del bundle.

use crate::commands::jobs::AppState;
use crate::error::AppResult;
use crate::ffmpeg::probe;
use crate::models::VideoInfo;
use tauri::Manager;

/// Analiza los metadatos de `path` con ffprobe de forma instantánea (solo cabecera,
/// sin escanear paquetes/keyframes). Los keyframes se cargan en paralelo vía
/// `load_keyframes` para que la UI quede lista de inmediato.
#[tauri::command]
pub async fn analyze_video(app: tauri::AppHandle, path: String) -> AppResult<VideoInfo> {
    let ffprobe = resolve_ffprobe(&app);
    probe::analyze_metadata(&path, &ffprobe).await
}

/// Escanea los keyframes del stream de video principal en segundo plano.
/// Si había un escaneo previo en curso (p.ej. el usuario cargó otro video),
/// se cancela y mata su `ffprobe` automáticamente antes de lanzar el nuevo.
#[tauri::command]
pub async fn load_keyframes(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    path: String,
) -> AppResult<Vec<u64>> {
    let ffprobe = resolve_ffprobe(&app);
    let handle = tokio::spawn(async move { probe::keyframes(&path, &ffprobe).await });
    state.replace_keyframes_task(handle.abort_handle());
    match handle.await {
        Ok(res) => res,
        // Cancelado porque el usuario abrió otro video: devolvemos lista vacía sin error.
        Err(_) => Ok(Vec::new()),
    }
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
