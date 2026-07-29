// === ffmpeg/runner.rs: ejecuta el proceso ffmpeg ===
//
// CONCEPTO RUST: async/await con tokio.
// `tokio::process::Command` es la versión asíncrona de `std::process::Command`.
// Permite lanzar ffmpeg sin bloquear el hilo de la GUI. Tauri ejecuta los
// comandos en un runtime async, por eso usamos `async fn` y `.await`.
//
// (La versión con streaming de progreso para stderr se añade en la Fase 4.)

use crate::error::{AppError, AppResult};
use tokio::process::Command;

/// Ejecuta `ffmpeg.exe` (ruta `exe`) con `args` y espera a que termine.
/// Devuelve AppError si ffmpeg falla (código distinto de cero).
pub async fn run_ffmpeg(exe: &str, args: Vec<String>) -> AppResult<()> {
    let mut cmd = Command::new(exe);
    cmd.args(&args);
    let mut child = cmd.spawn()?;
    let status = child.wait().await?;
    if status.success() {
        Ok(())
    } else {
        // Código de salida: `code()` es `Option<i32>` (None si señal).
        let code = status.code().unwrap_or(-1);
        Err(AppError::Ffmpeg(format!(
            "ffmpeg terminó con código {code}"
        )))
    }
}
