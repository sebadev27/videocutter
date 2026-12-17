// === ffmpeg/frame.rs: extracción rápida de un fotograma JPEG con FFmpeg ===
//
// Se usa como fallback automático del visor híbrido cuando el reproductor HTML5
// `<video>` de WebView2 no soporta el contenedor o códec del archivo (p.ej. TS,
// MKV con HEVC/AC3, AVI, etc.). Usa `-ss` antes de `-i` para salto rápido por
// entrada con decodificación precisa al instante pedido, escalando como máximo
// a `max_width` px para minimizar latencia y consumo de RAM.

use std::process::Stdio;
use tokio::process::Command;

use crate::error::{AppError, AppResult};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Formatea `ms` a segundos decimales con precisión de milisegundos para `-ss`.
pub(crate) fn format_seek_seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// Construye los argumentos de FFmpeg para extraer 1 fotograma JPEG en `time_ms`.
pub(crate) fn build_frame_args(path: &str, time_ms: u64, max_width: u32) -> Vec<String> {
    let clamped_w = max_width.clamp(160, 1920);
    // `scale` reduce frames 4K sin agrandar videos pequeños; `format=yuvj420p`
    // garantiza compatibilidad con mjpeg desde 10-bit, HDR o YUV de rango limitado.
    let scale_filter = format!("scale='min({clamped_w},iw)':-2,format=yuvj420p");
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format_seek_seconds(time_ms),
        "-i".into(),
        path.into(),
        "-an".into(),
        "-sn".into(),
        "-dn".into(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        scale_filter,
        "-strict".into(),
        "unofficial".into(),
        "-q:v".into(),
        "4".into(),
        "-f".into(),
        "image2pipe".into(),
        "-vcodec".into(),
        "mjpeg".into(),
        "pipe:1".into(),
    ]
}

async fn run_extract_once(
    ffmpeg_exe: &str,
    path: &str,
    time_ms: u64,
    max_width: u32,
) -> AppResult<Vec<u8>> {
    let args = build_frame_args(path, time_ms, max_width);
    let mut cmd = Command::new(ffmpeg_exe);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let child = cmd.spawn()?;
    let out = child.wait_with_output().await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(AppError::Ffmpeg(if stderr.is_empty() {
            format!("ffmpeg terminó con código {}", out.status.code().unwrap_or(-1))
        } else {
            stderr
        }));
    }
    Ok(out.stdout)
}

/// Extrae un fotograma JPEG de `path` en `time_ms` (redimensionado como máximo a
/// `max_width` px de ancho, manteniendo aspecto). Si `time_ms` cae justo en el
/// final del archivo y FFmpeg no produce bytes (o falla por EOF), reintenta 300 ms antes.
pub async fn extract_frame_jpeg(
    ffmpeg_exe: &str,
    path: &str,
    time_ms: u64,
    max_width: u32,
) -> AppResult<Vec<u8>> {
    let first = run_extract_once(ffmpeg_exe, path, time_ms, max_width).await;
    if let Ok(bytes) = &first {
        if !bytes.is_empty() {
            return first;
        }
    }

    // Al arrastrar la barra justo al 100%, el último frame puede estar unos ms antes.
    if time_ms > 0 {
        let fallback_ms = time_ms.saturating_sub(300);
        if let Ok(retry) = run_extract_once(ffmpeg_exe, path, fallback_ms, max_width).await {
            if !retry.is_empty() {
                return Ok(retry);
            }
        }
    }

    match first {
        Err(e) => Err(e),
        Ok(_) => Err(AppError::Ffmpeg(
            "No se pudo extraer un fotograma en esa posición.".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ffmpeg_path() -> String {
        format!("{}/resources/ffmpeg.exe", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn build_frame_args_usa_ss_antes_de_input_y_limita_ancho() {
        let args = build_frame_args("clip.mkv", 12_345, 5000);
        let ss_pos = args.iter().position(|a| a == "-ss").unwrap();
        let i_pos = args.iter().position(|a| a == "-i").unwrap();
        assert!(ss_pos < i_pos, "-ss debe ir antes de -i para seek rápido");
        assert_eq!(args[ss_pos + 1], "12.345");
        assert!(args.iter().any(|a| a == "scale='min(1920,iw)':-2,format=yuvj420p"));
    }

    #[tokio::test]
    async fn extract_frame_jpeg_devuelve_jpeg_valido() {
        if !std::path::Path::new(&ffmpeg_path()).exists() {
            eprintln!("ffmpeg.exe no presente; test omitido");
            return;
        }
        let video = std::env::temp_dir().join("vc_frame_test.mp4");
        let _ = std::process::Command::new(ffmpeg_path())
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=320x240:rate=25",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&video)
            .output();
        assert!(video.exists(), "no se pudo generar video de prueba");

        let jpeg = extract_frame_jpeg(&ffmpeg_path(), &video.to_string_lossy(), 750, 640)
            .await
            .expect("debe extraer un JPEG válido");
        assert!(jpeg.len() > 200, "JPEG demasiado pequeño: {}", jpeg.len());
        // Marcador JPEG SOI (FF D8) y EOI (FF D9).
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "falta cabecera SOI JPEG");
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9], "falta fin EOI JPEG");

        // Probar cerca del EOF exacto (fallback -300 ms).
        let eof_jpeg = extract_frame_jpeg(&ffmpeg_path(), &video.to_string_lossy(), 2000, 640)
            .await
            .expect("debe recuperar frame cerca de EOF");
        assert_eq!(&eof_jpeg[..2], &[0xFF, 0xD8]);

        let _ = std::fs::remove_file(&video);
    }
}
