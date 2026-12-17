// === jobs/queue.rs: definición de trabajos (corte, remux o unión) ===
//
// Cada trabajo lleva un `job_id` único y un `batch_gen` para soportar
// cancelación instantánea sin condiciones de carrera.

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
        batch_gen: u64,
        input: String,
        output: String,
        segment: Segment,
        profile: ExportProfile,
        report: Option<CompatReport>,
    },
    /// Reenvolver (remux) un archivo completo a otro contenedor.
    Remux {
        job_id: u64,
        batch_gen: u64,
        input: String,
        output: String,
        duration_ms: u64,
        report: CompatReport,
    },
    /// Cortar varios segmentos y unirlos en un único archivo (`-f concat -c copy`).
    Merge {
        job_id: u64,
        batch_gen: u64,
        input: String,
        output: String,
        out_ext: String,
        segments: Vec<Segment>,
        report: Option<CompatReport>,
    },
}

impl Job {
    pub fn job_id(&self) -> u64 {
        match self {
            Job::Cut { job_id, .. } | Job::Remux { job_id, .. } | Job::Merge { job_id, .. } => {
                *job_id
            }
        }
    }

    pub fn batch_gen(&self) -> u64 {
        match self {
            Job::Cut { batch_gen, .. }
            | Job::Remux { batch_gen, .. }
            | Job::Merge { batch_gen, .. } => *batch_gen,
        }
    }
}
