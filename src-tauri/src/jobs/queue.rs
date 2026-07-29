// === jobs/queue.rs: cola secuencial de trabajos (corte o remux) ===
//
// CONCEPTO RUST: `Arc<T>` para compartir entre hilos + `enum` con datos.
// `Arc<Mutex<VecDeque<Job>>>` permite que el comando de entrada (que encola)
// y el worker de fondo (que desencola) compartan la misma cola sin copiarla.
// El enum `Job` discrimina entre cortar un segmento y reenvolver (remux) un
// archivo completo; el worker hace `match` sobre la variante para construir
// los argumentos adecuados.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::error::{AppError, AppResult};
use crate::ffmpeg::compat::CompatReport;
use crate::models::{ExportProfile, Segment};

/// Trabajo de procesamiento. Cada variante lleva todo lo que el worker
/// necesita para ejecutar sin volver a consultar al frontend.
#[derive(Debug, Clone)]
pub enum Job {
    /// Cortar un segmento. `report` es Some cuando se cambia de contenedor con
    /// streams incompatibles (corte+remux); None para un corte `-c copy` puro.
    Cut {
        input: String,
        output: String,
        segment: Segment,
        profile: ExportProfile,
        report: Option<CompatReport>,
    },
    /// Reenvolver (remux) un archivo completo a otro contenedor.
    Remux {
        input: String,
        output: String,
        report: CompatReport,
    },
}

impl Job {
    /// Ruta de salida del trabajo (para notificar al frontend cuál terminó).
    pub fn output(&self) -> &str {
        match self {
            Job::Cut { output, .. } | Job::Remux { output, .. } => output,
        }
    }
}

/// Cola de trabajos. Se procesan de forma secuencial (un ffmpeg a la vez)
/// para máxima estabilidad.
#[derive(Default)]
pub struct JobQueue {
    inner: Arc<Mutex<VecDeque<Job>>>,
}

impl Clone for JobQueue {
    /// Clona el `Arc` (barato): ambos clones apuntan a la MISMA cola subyacente.
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl JobQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Añade un trabajo al final. Bloquea el mutex brevemente.
    pub fn enqueue(&self, job: Job) -> AppResult<()> {
        let mut q = self.inner.lock().map_err(|e| {
            AppError::Other(format!("Mutex envenenado: {e}"))
        })?;
        q.push_back(job);
        Ok(())
    }

    /// Extrae el primer trabajo (FIFO). Devuelve `None` si la cola está vacía.
    pub fn pop(&self) -> Option<Job> {
        self.inner.lock().ok().and_then(|mut q| q.pop_front())
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
