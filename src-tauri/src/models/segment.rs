// === models/segment.rs: un trozo de video a cortar ===
//
// CONCEPTO RUST: unidades de tiempo y tipos primitivos.
// Usamos `u64` (entero sin signo de 64 bits) para milisegundos porque nunca
// será negativo. En Rust los enteros no se desbordan silenciosamente en modo
// debug (hay pánico), y en release hacen wrap; por eso medimos en ms enteros
// en vez de float para evitar errores de precisión.

use serde::{Deserialize, Serialize};

/// Un segmento define el intervalo [start_ms, end_ms) del video que se cortará.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub label: Option<String>,
}

impl Segment {
    /// Duración del segmento en milisegundos.
    /// Los métodos se definen en un bloque `impl` (similar a métodos de clase).
    pub fn duration_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }
}
