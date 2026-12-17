// === ffmpeg/runner.rs: ejecuta ffmpeg con progreso en vivo y cancelación ===
//
// Inyecta `-progress pipe:1 -nostats` para leer bloques `key=value` desde
// stdout en tiempo real, mientras drena stderr en paralelo (evitando deadlocks)
// y escucha señales de cancelación para matar el proceso hijo de inmediato.

use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Notify;

use crate::error::{AppError, AppResult};
use crate::ffmpeg::progress::{parse_progress, Progress};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Espera hasta que `cancel_gen` difiera de `batch_gen`.
async fn wait_cancelled(cancel_gen: &AtomicU64, batch_gen: u64, notify: &Notify) {
    loop {
        let notified = notify.notified();
        if cancel_gen.load(Ordering::SeqCst) != batch_gen {
            return;
        }
        notified.await;
    }
}

/// Ejecuta `ffmpeg.exe` (ruta `exe`) con `args`, invocando `on_progress` por
/// cada bloque reportado en `-progress pipe:1`. Si `cancel_gen` cambia respecto
/// a `batch_gen`, mata el proceso hijo de inmediato y devuelve `AppError::Cancelled`.
pub async fn run_ffmpeg_with_progress<F>(
    exe: &str,
    args: Vec<String>,
    cancel_gen: &AtomicU64,
    batch_gen: u64,
    cancel_notify: &Notify,
    mut on_progress: F,
) -> AppResult<()>
where
    F: FnMut(Progress),
{
    if cancel_gen.load(Ordering::SeqCst) != batch_gen {
        return Err(AppError::Cancelled);
    }

    let mut full_args = Vec::with_capacity(args.len() + 3);
    full_args.push("-progress".into());
    full_args.push("pipe:1".into());
    full_args.push("-nostats".into());
    full_args.extend(args);

    let mut cmd = Command::new(exe);
    cmd.args(&full_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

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
    let mut cancelled = false;

    loop {
        tokio::select! {
            biased;
            _ = wait_cancelled(cancel_gen, batch_gen, cancel_notify) => {
                cancelled = true;
                break;
            }
            next = lines.next_line() => {
                match next {
                    Ok(Some(line)) => {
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
                    Ok(None) | Err(_) => break,
                }
            }
        }
    }

    if cancelled {
        let _ = child.kill().await;
        let _ = child.wait().await;
        stderr_task.abort();
        return Err(AppError::Cancelled);
    }

    let status = tokio::select! {
        biased;
        _ = wait_cancelled(cancel_gen, batch_gen, cancel_notify) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            stderr_task.abort();
            return Err(AppError::Cancelled);
        }
        st = child.wait() => st?,
    };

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
