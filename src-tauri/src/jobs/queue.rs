// === jobs/queue.rs: cola secuencial de trabajos de corte ===
//
// CONCEPTO RUST: concurrencia segura con `Mutex`.
// Un `Mutex<T>` garantiza acceso exclusivo al dato que envuelve: solo un hilo
// puede tener el `lock()` a la vez. Aquí lo usaremos para que la cola pueda ser
// compartida entre el hilo que recibe comandos del frontend y el worker que
// procesa los cortes de uno en uno.
//
// (Stub para la Fase 3.)

use crate::error::AppResult;
use crate::models::Segment;
use crate::models::ExportProfile;
use std::sync::Mutex;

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
    inner: Mutex<Vec<CutJob>>,
}

impl JobQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&self, job: CutJob) -> AppResult<()> {
        // `lock()` devuelve un `Result` (puede envenenarse si un hilo pánico
        // mientras lo tenía). Lo manejamos con `?`.
        let mut q = self.inner.lock().map_err(|e| {
            crate::error::AppError::Other(format!("Mutex envenenado: {e}"))
        })?;
        q.push(job);
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
