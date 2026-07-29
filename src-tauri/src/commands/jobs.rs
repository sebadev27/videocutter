// === commands/jobs.rs: encolar y cancelar cortes ===
//
// (Implementación real en la Fase 3.)
use crate::error::AppResult;
use crate::jobs::queue::{CutJob, JobQueue};
use crate::models::{ExportProfile, Segment};

/// Estado compartido de la cola. Tauri lo gestiona como `State`.
#[derive(Default)]
pub struct AppState {
    pub queue: JobQueue,
}

/// Encola un nuevo corte. El frontend lo invoca con el segmento y el perfil.
#[tauri::command]
pub fn enqueue_cut(
    state: tauri::State<'_, AppState>,
    input: String,
    output: String,
    segment: Segment,
    profile: ExportProfile,
) -> AppResult<()> {
    state.queue.enqueue(CutJob {
        input,
        output,
        segment,
        profile,
    })
}
