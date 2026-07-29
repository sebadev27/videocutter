// === lib.rs: punto de entrada de la lógica Rust ===
//
// CONCEPTO RUST: árbol de módulos.
// Cada `mod foo;` declara un módulo que Rust busca en `foo.rs` o `foo/mod.rs`.
// El orden y la visibilidad (`pub`) definen qué se puede usar desde dónde.
// Aquí declaramos los grandes bloques de la app. Los detalles viven en cada
// submódulo, manteniendo este archivo como índice legible.

mod commands;
mod error;
mod ffmpeg;
mod jobs;
mod models;
mod player;

// Re-exportamos AppState para usarlo en `run()` sin cualificar la ruta.
use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        // Plugin de diálogos nativos (abrir/guardar archivo). El frontend
        // lo usa vía `@tauri-apps/plugin-dialog`.
        .plugin(tauri_plugin_dialog::init())
        // `.manage()` registra estado compartido accesible desde los comandos
        // vía `tauri::State<T>`. Aquí inyectamos la cola de trabajos.
        .manage(AppState::default())
        // `generate_handler!` registra todos los comandos invocables desde JS.
        .invoke_handler(tauri::generate_handler![
            commands::ffprobe::analyze_video,
            commands::jobs::cut_segments,
            commands::convert::remux_preview,
            commands::convert::remux_run,
            commands::player::player_status,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
