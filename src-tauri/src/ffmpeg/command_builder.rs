// === ffmpeg/command_builder.rs: genera los argumentos para ffmpeg ===
//
// CONCEPTO RUST: `match` exhaustivo sobre enums.
// Al hacer `match` sobre `ExportProfile`, el compilador nos obliga a cubrir
// TODAS las variantes. Si añadimos una nueva en el futuro, el compilador nos
// avisará de todos los `match` que falten por actualizar. Esto evita bugs.
//
// (Implementación real en la Fase 3.)

use crate::models::{ExportProfile, Segment};

/// Devuelve los argumentos CLI de ffmpeg para cortar `segment` según `profile`.
/// Ejemplo del comando final (perfil Copy):
///   ffmpeg -y -ss <start> -to <end> -i input -c copy -avoid_negative_ts make_zero output
pub fn build_cut_args(
    input: &str,
    output: &str,
    segment: &Segment,
    profile: &ExportProfile,
) -> Vec<String> {
    let mut args = Vec::new();
    // `-y` sobrescribe el archivo de salida si existe.
    args.push("-y".into());
    // `-ss` antes de `-i` busca rápido por keyframe (stream copy friendly).
    args.push("-ss".into());
    args.push(secs_from_ms(segment.start_ms));
    args.push("-to".into());
    args.push(secs_from_ms(segment.end_ms));
    args.push("-i".into());
    args.push(input.into());

    // Codec: depende del perfil. Aquí se ve el `match` exhaustivo.
    match profile {
        ExportProfile::Copy => {
            args.push("-c".into());
            args.push("copy".into());
        }
        ExportProfile::H264 { crf, preset } => {
            args.push("-c:v".into());
            args.push("libx264".into());
            args.push("-crf".into());
            args.push(crf.to_string());
            args.push("-preset".into());
            args.push(preset.clone());
            args.push("-c:a".into());
            args.push("copy".into());
        }
        ExportProfile::H265 { crf, preset } => {
            args.push("-c:v".into());
            args.push("libx265".into());
            args.push("-crf".into());
            args.push(crf.to_string());
            args.push("-preset".into());
            args.push(preset.clone());
            args.push("-c:a".into());
            args.push("copy".into());
        }
        ExportProfile::Av1 { crf, speed } => {
            args.push("-c:v".into());
            args.push("libaom-av1".into());
            args.push("-crf".into());
            args.push(crf.to_string());
            args.push("-b:v".into());
            args.push("0".into());
            args.push("-cpu-used".into());
            args.push(speed.to_string());
            args.push("-c:a".into());
            args.push("copy".into());
        }
    }

    args.push("-avoid_negative_ts".into());
    args.push("make_zero".into());
    args.push(output.into());
    args
}

/// Convierte milisegundos a "HH:MM:SS.mmm" que entiende ffmpeg.
fn secs_from_ms(ms: u64) -> String {
    let total_s = ms / 1000;
    let ms_part = ms % 1000;
    let h = total_s / 3600;
    let m = (total_s % 3600) / 60;
    let s = total_s % 60;
    format!("{h:02}:{m:02}:{s:02}.{ms_part:03}")
}

/// Construye la ruta de salida automática para un segmento.
/// Reglas: mismo directorio y extensión que el input; nombre
/// `<stem>_<label|segN>.<ext>`. El label se sanea (solo alfanum, _ y -).
pub fn build_output_path(input: &str, segment: &Segment, index: usize) -> String {
    let path = std::path::Path::new(input);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("mp4");
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new(""));

    let suffix = match &segment.label {
        Some(l) if !l.is_empty() => sanitize_label(l),
        _ => format!("seg{}", index + 1),
    };
    let name = format!("{stem}_{suffix}.{ext}");
    parent.join(name).to_string_lossy().into_owned()
}

/// Sanea un label para usarlo en un nombre de archivo: deja solo
/// alfanuméricos, guion y subrayado; el resto a `_`.
fn sanitize_label(label: &str) -> String {
    label
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ExportProfile;

    fn seg(start_ms: u64, end_ms: u64) -> Segment {
        Segment {
            start_ms,
            end_ms,
            label: None,
        }
    }

    #[test]
    fn build_cut_args_copy_incluye_claves() {
        let args = build_cut_args(
            "C:/v/in.mp4",
            "C:/v/out.mp4",
            &seg(5_000, 10_000),
            &ExportProfile::Copy,
        );
        // Buscamos pares "clave valor" esperados en el vector de args.
        let contains_pair = |key: &str, val: &str| {
            let mut it = args.iter();
            while let Some(a) = it.next() {
                if a == key {
                    if let Some(v) = it.next() {
                        if v == val {
                            return true;
                        }
                    }
                }
            }
            false
        };
        assert!(contains_pair("-y", "-y") || args.iter().any(|a| a == "-y"));
        assert!(contains_pair("-ss", "00:00:05.000"));
        assert!(contains_pair("-to", "00:00:10.000"));
        assert!(contains_pair("-c", "copy"));
        assert!(contains_pair("-avoid_negative_ts", "make_zero"));
        assert!(args.iter().any(|a| a == "C:/v/in.mp4"));
        assert!(args.iter().any(|a| a == "C:/v/out.mp4"));
    }

    #[test]
    fn build_cut_args_h264_usa_libx264() {
        let args = build_cut_args(
            "in.mp4",
            "out.mp4",
            &seg(1_000, 2_000),
            &ExportProfile::H264 {
                crf: 23,
                preset: "fast".into(),
            },
        );
        assert!(args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "libx264"));
        assert!(args.windows(2).any(|w| w[0] == "-crf" && w[1] == "23"));
        // El audio debe copiarse, no recodificarse.
        assert!(args.windows(2).any(|w| w[0] == "-c:a" && w[1] == "copy"));
    }

    #[test]
    fn build_output_path_sin_label_usa_segN() {
        let out = build_output_path("C:/videos/peli.mp4", &seg(0, 1_000), 0);
        assert!(out.ends_with("peli_seg1.mp4"), "got: {out}");
    }

    #[test]
    fn build_output_path_con_label_lo_sanea() {
        let mut s = seg(0, 1_000);
        s.label = Some("intro 1/a".into());
        let out = build_output_path("C:/videos/peli.mkv", &s, 2);
        // Espacio y '/' se vuelven '_'.
        assert!(out.ends_with("peli_intro_1_a.mkv"), "got: {out}");
    }

    #[test]
    fn build_output_path_preserva_extension() {
        let out = build_output_path("video.mkv", &seg(0, 500), 0);
        assert!(out.ends_with(".mkv"), "got: {out}");
    }
}
