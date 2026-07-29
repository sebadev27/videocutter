// === commands/mod.rs: handlers IPC expuestos al frontend ===
//
// CONCEPTO RUST: macros de Tauri.
// `#[tauri::command]` marca una función asíncrona como invocable desde el
// frontend (JavaScript) vía `invoke('nombre', { args })`. Tauri serializa los
// argumentos JS a tipos Rust (con serde) y deserializa la respuesta de vuelta.
// El frontend nunca ejecuta Rust directamente: siempre pasa por este puente.
pub mod convert;
pub mod ffprobe;
pub mod jobs;
pub mod player;

pub use jobs::AppState;
