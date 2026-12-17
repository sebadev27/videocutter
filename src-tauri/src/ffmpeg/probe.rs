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
use std::process::Stdio;

use serde::Deserialize;
use tokio::process::Command;

use crate::error::{AppError, AppResult};
use crate::models::{StreamInfo, VideoInfo};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn ffprobe_cmd(exe: &str) -> Command {
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

// --- Modelos del JSON de ffprobe --------------------------------------------

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    #[serde(default)]
    format: FfprobeFormat,
}

#[derive(Debug, Deserialize, Default)]
struct FfprobeDisposition {
    #[serde(default)]
    attached_pic: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    index: u32,
    #[serde(default)]
    codec_type: String,
    #[serde(default)]
    codec_name: String,
    // `tags` es un mapa libre (lenguaje, título, etc.). Puede faltar.
    #[serde(default)]
    tags: Option<HashMap<String, String>>,
    #[serde(default)]
    disposition: Option<FfprobeDisposition>,
    #[serde(default)]
    avg_frame_rate: Option<String>,
    #[serde(default)]
    r_frame_rate: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct FfprobeFormat {
    // ffprobe entrega la duración como string "123.456" (segundos).
    #[serde(default)]
    duration: Option<String>,
    // "mov,mp4,m4a,3gp,3g2,mj2" para un mp4.
    #[serde(default)]
    format_name: Option<String>,
}

// --- API pública -------------------------------------------------------------

/// Precalienta `ffprobe.exe` en segundo plano al iniciar la app (`-version`)
/// para que el SO / Windows Defender ya lo tengan en caché antes del primer video.
pub async fn warmup(ffprobe_exe: &str) {
    let _ = ffprobe_cmd(ffprobe_exe)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
}

/// Analiza `path` con ffprobe y devuelve un `VideoInfo` completo (incluye keyframes).
/// `ffprobe_exe` es la ruta al binario empaquetado (resuelta por el llamador).
#[cfg(test)]
pub async fn analyze(path: &str, ffprobe_exe: &str) -> AppResult<VideoInfo> {
    let mut info = analyze_metadata(path, ffprobe_exe).await?;
    info.keyframes_ms = keyframes(path, ffprobe_exe).await.unwrap_or_default();
    Ok(info)
}

/// Analiza solo los metadatos de contenedor y streams (SIN escanear keyframes).
/// Mucho más rápido para `remux_preview`, `remux_run` y `cut_segments`, que no
/// necesitan la lista completa de keyframes.
pub async fn analyze_metadata(path: &str, ffprobe_exe: &str) -> AppResult<VideoInfo> {
    let (streams, duration_ms, container, fps) = probe_streams(path, ffprobe_exe).await?;
    // Tamaño del archivo via std::fs (más fiable que ffprobe format.size).
    let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    Ok(VideoInfo {
        path: path.to_string(),
        duration_ms,
        container,
        size_bytes,
        streams,
        keyframes_ms: Vec::new(),
        fps,
    })
}

// --- Helpers internos --------------------------------------------------------

/// Parsea una tasa de frames estilo ffprobe ("30000/1001", "25/1", "60") a f64.
/// Devuelve `None` para valores vacíos, "0/0", cero o fuera de rango razonable.
fn parse_frame_rate(raw: Option<&str>) -> Option<f64> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let val = if let Some((num_s, den_s)) = s.split_once('/') {
        let num: f64 = num_s.parse().ok()?;
        let den: f64 = den_s.parse().ok()?;
        if den <= 0.0 {
            return None;
        }
        num / den
    } else {
        s.parse::<f64>().ok()?
    };
    if val.is_finite() && val > 0.0 && val <= 1000.0 {
        Some(val)
    } else {
        None
    }
}

/// Consulta 1: streams + formato. Devuelve (streams, duration_ms, container, fps).
async fn probe_streams(
    path: &str,
    ffprobe_exe: &str,
) -> AppResult<(Vec<StreamInfo>, u64, String, Option<f64>)> {
    let out = ffprobe_cmd(ffprobe_exe)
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

    let container = pick_container_name(parsed.format.format_name.as_deref(), path);

    let mut primary_fps: Option<f64> = None;
    let streams: Vec<StreamInfo> = parsed
        .streams
        .into_iter()
        .map(|s| {
            let language = s
                .tags
                .and_then(|t| t.get("language").cloned())
                .filter(|l| l != "und" && !l.is_empty());
            let attached_pic = s
                .disposition
                .and_then(|d| d.attached_pic)
                .map(|v| v == 1)
                .unwrap_or(false);
            let codec_type = if s.codec_type.is_empty() {
                "unknown".to_string()
            } else {
                s.codec_type
            };
            let codec_name = if s.codec_name.is_empty() {
                "unknown".to_string()
            } else {
                s.codec_name
            };
            if primary_fps.is_none() && codec_type == "video" && !attached_pic {
                primary_fps = parse_frame_rate(s.avg_frame_rate.as_deref())
                    .or_else(|| parse_frame_rate(s.r_frame_rate.as_deref()));
            }
            StreamInfo {
                index: s.index,
                codec_type,
                codec_name,
                language,
                attached_pic,
            }
        })
        .collect();

    if streams.is_empty() {
        return Err(AppError::UnsupportedFormat(
            "El archivo no contiene pistas multimedia reconocibles.".into(),
        ));
    }

    Ok((streams, duration_ms, container, primary_fps))
}

/// Elige el nombre de contenedor más representativo: si `format_name` es una
/// lista (p.ej. "mov,mp4,m4a,3gp,3g2,mj2" o "matroska,webm") y coincide con la
/// extensión real del archivo, devuelve esa variante; si no, la primera.
fn pick_container_name(format_name: Option<&str>, path: &str) -> String {
    let raw = match format_name {
        Some(s) if !s.is_empty() => s,
        _ => return String::new(),
    };
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    let formats: Vec<&str> = raw.split(',').collect();
    if let Some(ref e) = ext {
        if let Some(matched) = formats.iter().find(|f| f.eq_ignore_ascii_case(e)) {
            return (*matched).to_string();
        }
    }
    formats.first().copied().unwrap_or("").to_string()
}

/// Consulta 2: posiciones de keyframes (en ms) del stream de video principal (`v:0`).
/// Usa `-of compact=p=0` en lugar de JSON para reducir consumo de CPU/RAM, con
/// fallback a `dts_time` si falta `pts_time` y `kill_on_drop(true)` para poder
/// abortar el escaneo de inmediato si el usuario abre otro video.
pub async fn keyframes(path: &str, ffprobe_exe: &str) -> AppResult<Vec<u64>> {
    let mut cmd = ffprobe_cmd(ffprobe_exe);
    cmd.args([
        "-v",
        "quiet",
        "-select_streams",
        "v:0",
        "-show_packets",
        "-show_entries",
        "packet=pts_time,dts_time,flags",
        "-of",
        "compact=p=0",
    ])
    .arg(path)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    let child = cmd.spawn()?;
    let out = child.wait_with_output().await?;

    if !out.status.success() {
        return Err(AppError::Ffmpeg(format!(
            "ffprobe keyframes falló: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut kfs = Vec::new();
    for line in text.lines() {
        let mut pts: Option<&str> = None;
        let mut dts: Option<&str> = None;
        let mut is_key = false;

        for field in line.split('|') {
            if let Some(v) = field.strip_prefix("flags=") {
                is_key = v.contains('K');
            } else if let Some(v) = field.strip_prefix("pts_time=") {
                if !v.is_empty() && v != "N/A" {
                    pts = Some(v);
                }
            } else if let Some(v) = field.strip_prefix("dts_time=") {
                if !v.is_empty() && v != "N/A" {
                    dts = Some(v);
                }
            }
        }

        if is_key {
            if let Some(t) = pts.or(dts) {
                if let Ok(secs) = t.parse::<f64>() {
                    if secs.is_finite() && secs >= 0.0 {
                        kfs.push((secs * 1000.0).round() as u64);
                    }
                }
            }
        }
    }
    kfs.sort_unstable();
    kfs.dedup();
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

        // El tamaño del archivo debe ser > 0 y el contenedor mp4 (no "mov").
        assert!(info.size_bytes > 0, "size_bytes debería ser > 0");
        assert_eq!(info.container, "mp4", "container inesperado: {}", info.container);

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

    #[test]
    fn parsea_stream_sin_codec_name_como_attachment_o_data() {
        let json = r#"{
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "h264" },
                { "index": 1, "codec_type": "data" },
                { "index": 2, "codec_type": "attachment", "tags": { "filename": "font.ttf" } }
            ],
            "format": { "duration": "12.5", "format_name": "matroska,webm" }
        }"#;
        let parsed: FfprobeOutput = serde_json::from_str(json).expect("debe parsear sin codec_name");
        assert_eq!(parsed.streams.len(), 3);
        assert_eq!(parsed.streams[1].codec_type, "data");
        assert_eq!(parsed.streams[1].codec_name, "");
        assert_eq!(parsed.streams[2].codec_type, "attachment");
    }

    #[test]
    fn parse_frame_rate_maneja_fracciones_y_casos_borde() {
        let ntsc = parse_frame_rate(Some("30000/1001")).unwrap();
        assert!((ntsc - 29.97).abs() < 0.01);
        assert_eq!(parse_frame_rate(Some("60/1")), Some(60.0));
        assert_eq!(parse_frame_rate(Some("24")), Some(24.0));
        assert_eq!(parse_frame_rate(Some("0/0")), None);
        assert_eq!(parse_frame_rate(Some("0/1")), None);
        assert_eq!(parse_frame_rate(None), None);
    }
}
