// === ffmpeg/runner.rs: ejecuta el proceso ffmpeg ===
//
// CONCEPTO RUST: async/await con tokio.
// `tokio::process::Command` es la versión asíncrona de `std::process::Command`.
// Permite lanzar ffmpeg sin bloquear el hilo de la GUI. Tauri ejecuta los
// comandos en un runtime async, por eso usamos `async fn` y `.await`.
//
// (La versión con streaming de progreso para stderr se añade en la Fase 4.)

use std::process::Stdio;

use crate::error::{AppError, AppResult};
use tokio::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Ejecuta `ffmpeg.exe` (ruta `exe`) con `args` y espera a que termine.
/// Captura `stderr` para reportar el motivo real en caso de fallo y evita
/// abrir una ventana de consola en Windows.
pub async fn run_ffmpeg(exe: &str, args: Vec<String>) -> AppResult<()> {
    let mut cmd = Command::new(exe);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd.output().await?;
    if out.status.success() {
        Ok(())
    } else {
        let code = out.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = last_error_lines(&stderr, 3);
        if detail.is_empty() {
            Err(AppError::Ffmpeg(format!(
                "ffmpeg terminó con código {code}"
            )))
        } else {
            Err(AppError::Ffmpeg(format!("código {code}: {detail}")))
        }
    }
}

/// Extrae las últimas `max_lines` líneas no vacías de stderr para un mensaje conciso.
fn last_error_lines(stderr: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join(" | ")
}
