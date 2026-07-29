// === jobs/queue.rs: cola secuencial de trabajos de corte ===
//
// CONCEPTO RUST: `Arc<T>` para compartir entre hilos.
// `Arc<Mutex<VecDeque<CutJob>>>` combina:
//   - `Arc`: referencia contada (propietario compartido). Varios hilos pueden
//     tener un `Arc` y todos apuntan al mismo dato. Se clona barato (solo
//     incrementa el contador).
//   - `Mutex`: acceso exclusivo (solo un hilo lockea a la vez).
//   - `VecDeque`: cola doble-ended; usamos `push_back`/`pop_front` (FIFO).
// Así un worker puede clonar la cola y drenarla mientras el comando de entrada
// sigue encolando nuevos jobs sin bloquearse.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::error::{AppError, AppResult};
use crate::models::{ExportProfile, Segment};

/// Un trabajo de corte individual.
#[derive(Debug, Clone)]
pub struct CutJob {
    pub input: String,
    pub output: String,
    pub segment: Segment,
    pub profile: ExportProfile,
}

/// Cola de trabajos. Se procesan de forma secuencial (un ffmpeg a la vez)
/// para máxima estabilidad.
#[derive(Default)]
pub struct JobQueue {
    inner: Arc<Mutex<VecDeque<CutJob>>>,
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
    pub fn enqueue(&self, job: CutJob) -> AppResult<()> {
        let mut q = self.inner.lock().map_err(|e| {
            AppError::Other(format!("Mutex envenenado: {e}"))
        })?;
        q.push_back(job);
        Ok(())
    }

    /// Extrae el primer trabajo (FIFO). Devuelve `None` si la cola está vacía.
    pub fn pop(&self) -> Option<CutJob> {
        self.inner.lock().ok().and_then(|mut q| q.pop_front())
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
