// === ffmpeg/compat.rs: clasificación de compatibilidad de codecs ===
//
// CONCEPTO RUST: enums con datos y `match` exhaustivo como máquina de estados.
// Cada stream del video de origen se clasifica en una `Action` según el
// contenedor de destino. La generación de argumentos de ffmpeg luego recorre
// estas acciones sin volver a preguntar "¿es compatible?": separación de
// responsabilidades entre "decidir" (aquí) y "ejecutar" (command_builder).

use crate::models::{StreamInfo, VideoInfo};

/// Acción a tomar con un stream al reenvolver (remux) a otro contenedor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Copiar sin recodificar (`-c:<tipo> copy`).
    Copy,
    /// Transcodificar al codec indicado (`-c:<tipo> <codec>`).
    /// Usado para audio/subs incompatibles (barato) y video incompatible (pesado).
    Transcode(&'static str),
    /// Descartar el stream (no mapearlo).
    Drop,
}

impl Action {
    pub fn is_copy(&self) -> bool {
        matches!(self, Action::Copy)
    }
    /// Devuelve el argumento de codec para `-c:<tipo> <valor>` (None si Drop).
    pub fn codec_arg(&self) -> Option<&'static str> {
        match self {
            Action::Copy => Some("copy"),
            Action::Transcode(c) => Some(c),
            Action::Drop => None,
        }
    }
}

/// Resumen de compatibilidad de un video frente a un contenedor de destino.
#[derive(Debug, Clone)]
pub struct CompatReport {
    /// Acción por cada stream del video (en el mismo orden que `VideoInfo.streams`).
    pub actions: Vec<(u32, Action)>,
    /// True si algún stream de VIDEO requiere recodificación (operación lenta).
    pub needs_video_reencode: bool,
    /// True si todo es `Copy` (remux puro, ultrarrápido).
    pub all_copy: bool,
}

impl CompatReport {
    /// Genera el report para `video` reenvolviendo a `target` ("mp4" | "mkv" | "ts").
    pub fn for_target(video: &VideoInfo, target: &str) -> Self {
        let mut actions = Vec::with_capacity(video.streams.len());
        let mut needs_video_reencode = false;
        let mut all_copy = true;

        for s in &video.streams {
            let a = action_for_stream(s, target);
            if matches!(s.codec_type.as_str(), "video")
                && !s.attached_pic
                && matches!(a, Action::Transcode(_))
            {
                needs_video_reencode = true;
            }
            if !a.is_copy() {
                all_copy = false;
            }
            actions.push((s.index, a));
        }

        Self {
            actions,
            needs_video_reencode,
            all_copy,
        }
    }
}

/// Clasifica un único stream frente al contenedor destino.
fn action_for_stream(s: &StreamInfo, target: &str) -> Action {
    match target.to_ascii_lowercase().as_str() {
        "mp4" => action_for_mp4(s),
        "mkv" => action_for_mkv(s),
        "ts" | "mpegts" => action_for_ts(s),
        // Destino desconocido: copiar (ffmpeg decidirá).
        _ => Action::Copy,
    }
}

// --- MP4 ---------------------------------------------------------------------
//
// MP4 admite: video h264/hevc/av1/mpeg4; audio aac/mp3/ac3/eac3/alac;
// subtítulos solo mov_text (tx3g). ASS/SRT/PGS/VobSub NO van en copy.

fn action_for_mp4(s: &StreamInfo) -> Action {
    if s.attached_pic {
        // Carátulas/miniaturas embebidas (mjpeg/png) se descartan para no
        // disparar recodificación de video ni fallos de muxing.
        return Action::Drop;
    }
    match s.codec_type.as_str() {
        "video" => match s.codec_name.as_str() {
            "h264" | "hevc" | "av1" | "mpeg4" | "mpeg2video" => Action::Copy,
            // VP8/VP9/Theora/VC1/FLV1... → recodificar a H.264 (pesado).
            _ => Action::Transcode("libx264"),
        },
        "audio" => match s.codec_name.as_str() {
            "aac" | "mp3" | "ac3" | "eac3" | "alac" => Action::Copy,
            // Opus/FLAC en MP4: posible con -strict experimental, pero frágil.
            // Por seguridad los recodificamos a AAC (barato).
            "opus" | "flac" | "vorbis" | "speex" | "wmav1" | "wmav2" => {
                Action::Transcode("aac")
            }
            _ => Action::Transcode("aac"),
        },
        "subtitle" => match s.codec_name.as_str() {
            // Ya están en formato nativo de MP4 → copiar directamente.
            "mov_text" | "tx3g" => Action::Copy,
            // Subs de texto → convertir a mov_text (transcodificación trivial).
            "ass" | "ssa" | "subrip" | "srt" | "webvtt" => Action::Transcode("mov_text"),
            // Subs de imagen (PGS, VobSub, DVB) → no convertibles sin OCR.
            _ => Action::Drop,
        },
        _ => Action::Drop,
    }
}

// --- MKV ---------------------------------------------------------------------
//
// Matroska admite prácticamente todo (es el contenedor más flexible).
// Caso especial: si el origen ya es MKV, `Copy` para todo.

fn action_for_mkv(s: &StreamInfo) -> Action {
    if s.attached_pic {
        return Action::Drop;
    }
    match s.codec_type.as_str() {
        "video" | "audio" => Action::Copy,
        // ASS/SRT/PGS/VobSub todos van en MKV.
        "subtitle" => Action::Copy,
        _ => Action::Drop,
    }
}

// --- TS (MPEG Transport Stream) ----------------------------------------------
//
// TS es restrictivo: típicamente H.264/H.265/MPEG-2 video + AAC/AC3/E-AC3
// audio. Subs DVB van en copy; subs de texto (ASS/SRT) no son nativos de TS.

fn action_for_ts(s: &StreamInfo) -> Action {
    if s.attached_pic {
        return Action::Drop;
    }
    match s.codec_type.as_str() {
        "video" => match s.codec_name.as_str() {
            "h264" | "hevc" | "mpeg2video" => Action::Copy,
            _ => Action::Transcode("libx264"),
        },
        "audio" => match s.codec_name.as_str() {
            "aac" | "ac3" | "eac3" | "mp3" | "mp2" => Action::Copy,
            _ => Action::Transcode("aac"),
        },
        "subtitle" => match s.codec_name.as_str() {
            "dvb_subtitle" | "dvbsub" => Action::Copy,
            // ASS/SRT no son nativos de TS → dropear (no hay transcodificación
            // razonable; TS no lleva subs de texto).
            _ => Action::Drop,
        },
        _ => Action::Drop,
    }
}

// --- Tests -------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn vstream(index: u32, codec: &str) -> StreamInfo {
        StreamInfo {
            index,
            codec_type: "video".into(),
            codec_name: codec.into(),
            language: None,
            attached_pic: false,
        }
    }
    fn astream(index: u32, codec: &str) -> StreamInfo {
        StreamInfo {
            index,
            codec_type: "audio".into(),
            codec_name: codec.into(),
            language: None,
            attached_pic: false,
        }
    }
    fn sstream(index: u32, codec: &str) -> StreamInfo {
        StreamInfo {
            index,
            codec_type: "subtitle".into(),
            codec_name: codec.into(),
            language: None,
            attached_pic: false,
        }
    }

    fn video_with(streams: Vec<StreamInfo>) -> VideoInfo {
        VideoInfo {
            path: "x".into(),
            duration_ms: 1000,
            container: "matroska".into(),
            size_bytes: 1_000_000,
            streams,
            keyframes_ms: vec![0],
            fps: Some(30.0),
        }
    }

    #[test]
    fn mp4_h264_aac_srt_todo_copy_o_transcode_liviano() {
        let v = video_with(vec![
            vstream(0, "h264"),
            astream(1, "aac"),
            sstream(2, "subrip"),
        ]);
        let r = CompatReport::for_target(&v, "mp4");
        assert_eq!(r.actions[0].1, Action::Copy); // video
        assert_eq!(r.actions[1].1, Action::Copy); // audio
        assert_eq!(r.actions[2].1, Action::Transcode("mov_text")); // subs
        assert!(!r.needs_video_reencode);
        assert!(!r.all_copy); // los subs transcodifican
    }

    #[test]
    fn mp4_vp9_vorbis_necesita_reencode_video() {
        let v = video_with(vec![vstream(0, "vp9"), astream(1, "vorbis")]);
        let r = CompatReport::for_target(&v, "mp4");
        assert_eq!(r.actions[0].1, Action::Transcode("libx264"));
        assert_eq!(r.actions[1].1, Action::Transcode("aac"));
        assert!(r.needs_video_reencode);
        assert!(!r.all_copy);
    }

    #[test]
    fn mp4_pgs_se_dropea() {
        let v = video_with(vec![vstream(0, "h264"), sstream(1, "hdmv_pgs_subtitle")]);
        let r = CompatReport::for_target(&v, "mp4");
        assert_eq!(r.actions[1].1, Action::Drop);
    }

    #[test]
    fn mkv_todo_copy() {
        let v = video_with(vec![
            vstream(0, "vp9"),
            astream(1, "vorbis"),
            sstream(2, "ass"),
        ]);
        let r = CompatReport::for_target(&v, "mkv");
        assert!(r.all_copy);
        assert!(!r.needs_video_reencode);
    }

    #[test]
    fn ts_dvb_sub_copy_srt_drop() {
        let v = video_with(vec![
            vstream(0, "h264"),
            sstream(1, "dvb_subtitle"),
            sstream(2, "subrip"),
        ]);
        let r = CompatReport::for_target(&v, "ts");
        assert_eq!(r.actions[0].1, Action::Copy);
        assert_eq!(r.actions[1].1, Action::Copy); // DVB sub
        assert_eq!(r.actions[2].1, Action::Drop); // SRT en TS
    }

    #[test]
    fn all_copy_true_cuando_solo_h264_aac() {
        let v = video_with(vec![vstream(0, "h264"), astream(1, "aac")]);
        let r = CompatReport::for_target(&v, "mp4");
        assert!(r.all_copy);
        assert!(!r.needs_video_reencode);
    }

    #[test]
    fn mp4_attached_pic_se_dropea_sin_reencode_video() {
        let cover = StreamInfo {
            index: 2,
            codec_type: "video".into(),
            codec_name: "mjpeg".into(),
            language: None,
            attached_pic: true,
        };
        let v = video_with(vec![vstream(0, "h264"), astream(1, "aac"), cover]);
        let r = CompatReport::for_target(&v, "mp4");
        assert_eq!(r.actions[0].1, Action::Copy);
        assert_eq!(r.actions[1].1, Action::Copy);
        assert_eq!(r.actions[2].1, Action::Drop);
        assert!(!r.needs_video_reencode);
        assert!(!r.all_copy);
    }

    #[test]
    fn mp4_mov_text_se_copia() {
        let v = video_with(vec![vstream(0, "h264"), sstream(1, "mov_text")]);
        let r = CompatReport::for_target(&v, "mp4");
        assert_eq!(r.actions[1].1, Action::Copy);
        assert!(r.all_copy);
    }
}

// === Tests de integración con archivos reales (ffprobe real → compat) ========

#[cfg(test)]
mod integration {
    use super::*;
    use crate::ffmpeg::probe;

    fn ffprobe_path() -> String {
        format!("{}/resources/ffprobe.exe", env!("CARGO_MANIFEST_DIR"))
    }
    fn ffmpeg_path() -> String {
        format!("{}/resources/ffmpeg.exe", env!("CARGO_MANIFEST_DIR"))
    }

    /// Genera un video de 2s con H.264 + AAC en el contenedor indicado.
    /// `fmt` es el formato de ffmpeg ("matroska" | "mp4" | "mpegts").
    fn make(ext: &str, fmt: &str) -> std::path::PathBuf {
        let out = std::env::temp_dir().join(format!("vc_compat.{ext}"));
        let _ = std::process::Command::new(ffmpeg_path())
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=160x120:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-f",
                fmt,
            ])
            .arg(&out)
            .output();
        out
    }

    #[tokio::test]
    async fn mkv_h264_aac_a_mp4_es_all_copy() {
        if !std::path::Path::new(&ffprobe_path()).exists() {
            eprintln!("ffprobe.exe no presente; test omitido");
            return;
        }
        let f = make("mkv", "matroska");
        assert!(f.exists(), "no se generó el mkv de prueba");
        let info = probe::analyze(&f.to_string_lossy(), &ffprobe_path())
            .await
            .expect("analyze");
        let r = CompatReport::for_target(&info, "mp4");
        assert!(r.all_copy, "esperaba all_copy: {:?}", r.actions);
        assert!(!r.needs_video_reencode);
        let _ = std::fs::remove_file(&f);
    }

    #[tokio::test]
    async fn ts_h264_aac_a_mp4_es_all_copy() {
        if !std::path::Path::new(&ffprobe_path()).exists() {
            eprintln!("ffprobe.exe no presente; test omitido");
            return;
        }
        let f = make("ts", "mpegts");
        assert!(f.exists(), "no se generó el ts de prueba");
        let info = probe::analyze(&f.to_string_lossy(), &ffprobe_path())
            .await
            .expect("analyze");
        let r = CompatReport::for_target(&info, "mp4");
        assert!(r.all_copy, "esperaba all_copy: {:?}", r.actions);
        assert!(!r.needs_video_reencode);
        let _ = std::fs::remove_file(&f);
    }
}
