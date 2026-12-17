// === jobs/queue.rs: definición de trabajos (corte o remux) ===
//
// Cada trabajo lleva un `job_id` único generado por `AppState` para que el
// frontend empareje eventos `cut-done` / `cut-error` sin depender de rutas.

use crate::ffmpeg::compat::CompatReport;
use crate::models::{ExportProfile, Segment};

/// Trabajo de procesamiento. Cada variante lleva todo lo que el worker
/// necesita para ejecutar sin volver a consultar al frontend.
#[derive(Debug, Clone)]
pub enum Job {
    /// Cortar un segmento. `report` es Some cuando se cambia de contenedor con
    /// streams incompatibles (corte+remux); None para un corte `-c copy` puro.
    Cut {
        job_id: u64,
        input: String,
        output: String,
        segment: Segment,
        profile: ExportProfile,
        report: Option<CompatReport>,
    },
    /// Reenvolver (remux) un archivo completo a otro contenedor.
    Remux {
        job_id: u64,
        input: String,
        output: String,
        duration_ms: u64,
        report: CompatReport,
    },
}
