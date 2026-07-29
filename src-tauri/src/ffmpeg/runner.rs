// === ffmpeg/runner.rs: ejecuta el proceso ffmpeg ===
//
// CONCEPTO RUST: async/await con tokio.
// `tokio::process::Command` es la versión asíncrona de `std::process::Command`.
// Permite lanzar ffmpeg sin bloquear el hilo de la GUI y leer su stderr en
// streaming. Tauri ejecuta los comandos en un runtime async, por eso usamos
// `async fn` y `.await`.
//
// (Implementación real en la Fase 3; aquí un stub que será extendido.)

use crate::error::AppResult;
use tokio::process::Command;

/// Ejecuta ffmpeg con `args` y devuelve el stdout completado.
/// (Más adelante se sustituirá por una versión que emita progreso en streaming.)
pub async fn run_ffmpeg(args: Vec<String>) -> AppResult<()> {
    // `?` propaga el error: si `Command::new` falla, devuelve AppError::Io.
    let mut cmd = Command::new("ffmpeg");
    cmd.args(&args);
    // `spawn()` arranca el proceso sin esperar a que termine.
    let mut child = cmd.spawn()?;
    let status = child.wait().await?;
    if status.success() {
        Ok(())
    } else {
        Err(crate::error::AppError::Ffmpeg(format!(
            "ffmpeg terminó con código {status}"
        )))
    }
}
