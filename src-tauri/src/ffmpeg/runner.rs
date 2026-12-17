// === ffmpeg/runner.rs: ejecuta ffmpeg con streaming de progreso en vivo ===
//
// Inyecta `-progress pipe:1 -nostats` para leer bloques `key=value` desde
// stdout en tiempo real, mientras drena stderr en paralelo (evitando deadlocks)
// para informar el motivo real si ffmpeg falla.

use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use crate::error::{AppError, AppResult};
use crate::ffmpeg::progress::{parse_progress, Progress};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Ejecuta `ffmpeg.exe` (ruta `exe`) con `args`, invocando `on_progress` por
/// cada bloque reportado en `-progress pipe:1`. Captura `stderr` para reportar
/// errores claros y evita abrir consola en Windows.
pub async fn run_ffmpeg_with_progress<F>(
    exe: &str,
    args: Vec<String>,
    mut on_progress: F,
) -> AppResult<()>
where
    F: FnMut(Progress),
{
    let mut full_args = Vec::with_capacity(args.len() + 3);
    full_args.push("-progress".into());
    full_args.push("pipe:1".into());
    full_args.push("-nostats".into());
    full_args.extend(args);

    let mut cmd = Command::new(exe);
    cmd.args(&full_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::Other("No se pudo capturar stdout de ffmpeg".into()))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::Other("No se pudo capturar stderr de ffmpeg".into()))?;

    // Drena stderr concurrentemente para no llenar el buffer del pipe.
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut block = String::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let is_end_of_block = line.starts_with("progress=");
        block.push_str(&line);
        block.push('\n');
        if is_end_of_block {
            if let Some(p) = parse_progress(&block) {
                on_progress(p);
            }
            block.clear();
        }
    }

    let status = child.wait().await?;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if status.success() {
        Ok(())
    } else {
        let code = status.code().unwrap_or(-1);
        let detail = last_error_lines(&stderr_text, 3);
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
