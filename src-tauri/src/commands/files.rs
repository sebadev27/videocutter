// === commands/files.rs: abrir/guardar archivos ===
//
// CONCEPTO RUST: comando async de Tauri.
// `tauri::command` + `async fn` permite esperar diálogos sin congelar la GUI.
// (Implementación real en la Fase 2.)

use crate::error::AppResult;

/// Devuelve la ruta del archivo de video elegido por el usuario.
/// (Stub: usa el plugin de diálogo cuando se implemente.)
#[tauri::command]
pub async fn open_video_file() -> AppResult<Option<String>> {
    Ok(None)
}
