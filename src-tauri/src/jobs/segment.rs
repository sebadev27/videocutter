// === jobs/segment.rs: gestor de la lista de segmentos ===
//
// CONCEPTO RUST: `Vec<T>` y borrow vs. owned.
// `Vec<T>` es el vector dinámico (lista creíble) de Rust. Aquí gestionamos
// la lista de segmentos que el usuario va añadiendo. Los métodos toman
// `&self`/`&mut self` (referencias) para no copiar la lista entera en cada
// llamada: `&mut` permite modificar, `&` solo leer.
//
// (Stub para la Fase 2.)

use crate::models::Segment;

/// Mantiene la lista de segmentos seleccionados por el usuario.
#[derive(Debug, Default)]
pub struct SegmentManager {
    segments: Vec<Segment>,
}

impl SegmentManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, segment: Segment) {
        self.segments.push(segment);
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.segments.len() {
            // `swap_remove` es O(1): intercambia con el último y elimina.
            self.segments.swap_remove(index);
        }
    }

    /// Devuelve un slice (vista por referencia) sobre los segmentos.
    pub fn list(&self) -> &[Segment] {
        &self.segments
    }
}
