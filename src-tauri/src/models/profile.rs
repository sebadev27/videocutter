// === models/profile.rs: cómo exportar un segmento ===
//
// CONCEPTO RUST: `enum` con datos asociados (enum algebraico).
// A diferencia de los enums de C/Java, las variantes de un enum en Rust pueden
// contener datos. Así modelamos los modos de exportación:
//   - `Copy`: cortar sin recodificar (ultra rápido, keyframe-accurate).
//   - `H264 { crf, preset }`: recodificar a H.264 con esos parámetros.
//   - `H265 { crf, preset }`: recodificar a H.265/HEVC.
//   - `Av1 { crf, speed }`: recodificar a AV1.
// El `match` exhaustivo nos obliga a tratar cada caso al generar el comando.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ExportProfile {
    Copy,
    H264 { crf: u32, preset: String },
    H265 { crf: u32, preset: String },
    Av1 { crf: u32, speed: u32 },
}

impl Default for ExportProfile {
    /// El perfil por defecto es `Copy` (priorizamos velocidad).
    /// `Default` permite construir un valor "vacío" estándar.
    fn default() -> Self {
        ExportProfile::Copy
    }
}
