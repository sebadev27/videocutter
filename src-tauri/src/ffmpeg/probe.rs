// === ffmpeg/probe.rs: análisis de archivos de video con ffprobe ===
//
// CONCEPTO RUST: `async fn` con tokio y deserialización tipada.
// ffprobe se invoca con `-print_format json` para obtener salida estructurada.
// En vez de parsear strings a mano, definimos `struct` que reflejan el JSON y
// dejamos que `serde_json` haga el mapeo. Si ffprobe cambia un campo, la struct
// sigue funcionando gracias a `#[serde(default)]` y `Option<T>` (campos ausentes
// se vuelven `None` en vez de fallar).
//
// Dos consultas a ffprobe:
//   1) `-show_format -show_streams`: metadatos del contenedor y las pistas.
//   2) `-show_packets` (solo stream de video): para hallar keyframes (flag "K").

use std::collections::HashMap;

use serde::Deserialize;
use tokio::process::Command;

use crate::error::{AppError, AppResult};
use crate::models::{StreamInfo, VideoInfo};

// --- Modelos del JSON de ffprobe --------------------------------------------

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    streams: Vec<FfprobeStream>,
    format: FfprobeFormat,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    index: u32,
    codec_type: String,
    codec_name: String,
    // `tags` es un mapa libre (lenguaje, título, etc.). Puede faltar.
    #[serde(default)]
    tags: Option<HashMap<String, String>>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    // ffprobe entrega la duración como string "123.456" (segundos).
    duration: Option<String>,
    // "mov,mp4,m4a,3gp,3g2,mj2" para un mp4. Tomamos el primero.
    format_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobePackets {
    packets: Vec<FfprobePacket>,
}

#[derive(Debug, Deserialize)]
struct FfprobePacket {
    pts_time: Option<String>,
    // "K_" si es keyframe, "D_" si no. Buscamos la 'K'.
    flags: Option<String>,
}

// --- API pública -------------------------------------------------------------

/// Analiza `path` con ffprobe y devuelve un `VideoInfo` completo.
/// `ffprobe_exe` es la ruta al binario empaquetado (resuelta por el llamador).
pub async fn analyze(path: &str, ffprobe_exe: &str) -> AppResult<VideoInfo> {
    let (streams, duration_ms, container) = probe_streams(path, ffprobe_exe).await?;
    let keyframes_ms = keyframes(path, ffprobe_exe).await.unwrap_or_default();
    Ok(VideoInfo {
        path: path.to_string(),
        duration_ms,
        container,
        streams,
        keyframes_ms,
    })
}

// --- Helpers internos --------------------------------------------------------

/// Consulta 1: streams + formato. Devuelve (streams, duration_ms, container).
async fn probe_streams(
    path: &str,
    ffprobe_exe: &str,
) -> AppResult<(Vec<StreamInfo>, u64, String)> {
    let out = Command::new(ffprobe_exe)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .await?;

    if !out.status.success() {
        return Err(AppError::Ffmpeg(format!(
            "ffprobe falló: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }

    let parsed: FfprobeOutput = serde_json::from_slice(&out.stdout)
        .map_err(|e| AppError::Other(format!("parseo JSON ffprobe: {e}")))?;

    let duration_ms = parsed
        .format
        .duration
        .and_then(|d| d.parse::<f64>().ok())
        .map(|s| (s * 1000.0).round() as u64)
        .unwrap_or(0);

    let container = parsed
        .format
        .format_name
        .unwrap_or_default()
        .split(',')
        .next()
        .unwrap_or("")
        .to_string();

    let streams = parsed
        .streams
        .into_iter()
        .map(|s| {
            let language = s
                .tags
                .and_then(|t| t.get("language").cloned())
                .filter(|l| l != "und" && !l.is_empty());
            StreamInfo {
                index: s.index,
                codec_type: s.codec_type,
                codec_name: s.codec_name,
                language,
            }
        })
        .collect();

    Ok((streams, duration_ms, container))
}

/// Consulta 2: posiciones de keyframes (en ms) del stream de video.
/// Usa `-show_packets` (más rápido que `-show_frames`) y filtra por flag "K".
async fn keyframes(path: &str, ffprobe_exe: &str) -> AppResult<Vec<u64>> {
    let out = Command::new(ffprobe_exe)
        .args([
            "-v",
            "quiet",
            "-select_streams",
            "v",
            "-show_packets",
            "-show_entries",
            "packet=pts_time,flags",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .await?;

    if !out.status.success() {
        return Err(AppError::Ffmpeg(format!(
            "ffprobe keyframes falló: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }

    let parsed: FfprobePackets = serde_json::from_slice(&out.stdout)
        .map_err(|e| AppError::Other(format!("parseo keyframes: {e}")))?;

    let mut kfs = Vec::new();
    for p in parsed.packets {
        let is_key = p
            .flags
            .as_deref()
            .map(|f| f.contains('K'))
            .unwrap_or(false);
        if is_key {
            if let Some(t) = p.pts_time {
                if let Ok(secs) = t.parse::<f64>() {
                    kfs.push((secs * 1000.0).round() as u64);
                }
            }
        }
    }
    Ok(kfs)
}

// --- Tests -------------------------------------------------------------------
//
// CONCEPTO RUST: tests inline con `#[cfg(test)]` y `#[tokio::test]`.
// Los tests viven junto al código (módulo `tests`). `#[cfg(test)]` hace que solo
// se compilen al correr `cargo test`, sin afectar al binario final.
// `#[tokio::test]` crea un runtime async para poder `.await` dentro del test.

#[cfg(test)]
mod tests {
    use super::*;

    /// Ruta al ffprobe.exe empaquetado en `src-tauri/resources/`.
    fn ffprobe_path() -> String {
        format!("{}/resources/ffprobe.exe", env!("CARGO_MANIFEST_DIR"))
    }

    /// Ruta al ffmpeg.exe empaquetado (para generar el video de prueba).
    fn ffmpeg_path() -> String {
        format!("{}/resources/ffmpeg.exe", env!("CARGO_MANIFEST_DIR"))
    }

    /// Genera un mp4 corto con `testsrc` (patrón de barras) y GOP=30 para que
    /// haya un keyframe cada ~1 s. Devuelve la ruta del archivo creado.
    fn make_test_video() -> std::path::PathBuf {
        let out = std::env::temp_dir().join("vc_probe_test.mp4");
        let _ = std::process::Command::new(ffmpeg_path())
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=3:size=320x240:rate=30",
                "-c:v",
                "libx264",
                "-g",
                "30", // GOP 30 → keyframe cada 30 frames = 1 s
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&out)
            .output();
        out
    }

    #[tokio::test]
    async fn analyze_devuelve_info_valida() {
        if !std::path::Path::new(&ffprobe_path()).exists() {
            eprintln!("ffprobe.exe no presente; test omitido");
            return;
        }
        let video = make_test_video();
        assert!(video.exists(), "no se pudo generar el video de prueba");

        let info = analyze(
            &video.to_string_lossy(),
            &ffprobe_path(),
        )
        .await
        .expect("analyze debe funcionar");

        // Duración ~3 s => 2900..3100 ms.
        assert!(info.duration_ms >= 2900 && info.duration_ms <= 3100,
            "duration_ms inesperado: {}", info.duration_ms);

        // Debe haber al menos un stream de video con codec h264.
        assert!(info.streams.iter().any(|s| s.codec_type == "video" && s.codec_name == "h264"),
            "no se halló stream de video h264: {:?}", info.streams);

        // Con GOP=30 y 3 s de video, esperamos ~3-4 keyframes.
        assert!(!info.keyframes_ms.is_empty(), "no se hallaron keyframes");
        assert!(info.keyframes_ms.len() <= 6,
            "demasiados keyframes: {:?}", info.keyframes_ms);

        // El primer keyframe debe estar en 0 ms.
        assert_eq!(*info.keyframes_ms.first().unwrap(), 0,
            "el primer keyframe debería ser 0: {:?}", info.keyframes_ms);

        let _ = std::fs::remove_file(&video);
    }
}
