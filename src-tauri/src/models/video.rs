// === models/video.rs: información sobre un archivo de video ===
//
// CONCEPTO RUST: `struct`, `derive` y `serde`.
// Una `struct` agrupa datos relacionados. Los `#[derive(...)]` generan
// automáticamente implementaciones de traits (interfaces) estándar:
//   - `Debug`: permite imprimir la struct con `{:?}` (útil para logs).
//   - `Clone`: permite duplicar el valor (por valor, no por referencia).
//   - `serde::Serialize, Deserialize`: convierte a/desde JSON. Tauri envía
//     datos entre Rust y el frontend (JS) serializados en JSON, por eso
//     casi todos nuestros modelos implementan estos traits.

use serde::{Deserialize, Serialize};

/// Metadatos de una pista individual (video, audio o subtítulo).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamInfo {
    pub index: u32,
    pub codec_type: String, // "video" | "audio" | "subtitle"
    pub codec_name: String, // "h264", "hevc", "av1", "aac", "opus"...
    pub language: Option<String>,
    /// True cuando es una carátula/miniatura embebida (`disposition.attached_pic == 1`).
    #[serde(default)]
    pub attached_pic: bool,
}

/// Información completa de un archivo de video, obtenida vía ffprobe.
/// (Se completará en la Fase 1 al implementar `commands/ffprobe.rs`.)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoInfo {
    pub path: String,
    pub duration_ms: u64,
    pub container: String, // "mp4", "mkv", "mov"...
    /// Tamaño del archivo en bytes (vía `std::fs::metadata`). Sirve para
    /// estimar el tamaño de los cortes sin recodificar (bitrate se preserva).
    pub size_bytes: u64,
    pub streams: Vec<StreamInfo>,
    /// Posiciones de los keyframes (en ms). Sirven para mostrar al usuario
    /// la precisión real de un corte sin recodificar (Fase 3+).
    pub keyframes_ms: Vec<u64>,
    /// Fotogramas por segundo del stream de video principal (si existe).
    #[serde(default)]
    pub fps: Option<f64>,
}
