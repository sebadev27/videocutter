// === ffmpeg/command_builder.rs: genera los argumentos para ffmpeg ===
//
// CONCEPTO RUST: `match` exhaustivo sobre enums.
// Al hacer `match` sobre `ExportProfile`, el compilador nos obliga a cubrir
// TODAS las variantes. Si añadimos una nueva en el futuro, el compilador nos
// avisará de todos los `match` que falten por actualizar. Esto evita bugs.
//
// (Implementación real en la Fase 3.)

use crate::ffmpeg::compat::{Action, CompatReport};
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

/// Construye argumentos para **cortar + reenvolver** a la vez: igual que
/// `build_cut_args` pero, en vez de `-c copy` global, aplica los codecs por
/// stream del `CompatReport`. Se usa cuando se corta un segmento y se cambia
/// de contenedor con streams incompatibles (p.ej. MKV+h264+vorbis → MP4:
/// copiar video, recodificar audio a AAC dentro del corte).
pub fn build_cut_remux_args(
    input: &str,
    output: &str,
    segment: &Segment,
    report: &CompatReport,
) -> Vec<String> {
    let mut args = vec![
        "-y".into(),
        "-ss".into(),
        secs_from_ms(segment.start_ms),
        "-to".into(),
        secs_from_ms(segment.end_ms),
        "-i".into(),
        input.into(),
    ];

    // Mapea solo los streams no-Drop.
    for (idx, action) in &report.actions {
        if !matches!(action, Action::Drop) {
            args.push("-map".into());
            args.push(format!("0:{idx}"));
        }
    }

    if report.all_copy {
        args.push("-c".into());
        args.push("copy".into());
    } else {
        for (idx, action) in &report.actions {
            if let Some(codec) = action.codec_arg() {
                args.push(format!("-c:{idx}").into());
                args.push(codec.into());
            }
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

/// Construye la ruta de salida automática para un segmento, preservando
/// la extensión del input. Delega en `build_output_path_with_ext`.
pub fn build_output_path(input: &str, segment: &Segment, index: usize) -> String {
    let ext = std::path::Path::new(input)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4")
        .to_string();
    build_output_path_with_ext(input, segment, index, &ext)
}

/// Igual que `build_output_path` pero permite forzar la extensión de salida
/// (`ext` sin punto). Útil cuando el contenedor destino difiere del de origen
/// (p.ej. cortar un MKV y entregar MP4 recortado).
pub fn build_output_path_with_ext(
    input: &str,
    segment: &Segment,
    index: usize,
    ext: &str,
) -> String {
    let path = std::path::Path::new(input);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new(""));

    let suffix = match &segment.label {
        Some(l) if !l.is_empty() => sanitize_label(l),
        _ => format!("seg{}", index + 1),
    };
    let name = format!("{stem}_{suffix}.{ext}");
    parent.join(name).to_string_lossy().into_owned()
}

/// Construye la ruta de salida para un remux: mismo directorio y stem que el
/// input, con la extensión del contenedor destino (`target_ext`, sin punto).
/// Ej: "C:/v/peli.mkv" + "mp4" → "C:/v/peli.mp4".
pub fn build_remux_output_path(input: &str, target_ext: &str) -> String {
    let path = std::path::Path::new(input);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new(""));
    let name = format!("{stem}.{target_ext}");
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

/// Construye los argumentos de ffmpeg para reenvolver (remux) `input` a
/// `output` según un `CompatReport`. Mapea solo los streams no-Drop y aplica
/// el codec por stream individual con `-c:<index>` (más verboso pero 100%
/// correcto sin necesidad de agrupar por tipo). Si todo es `Copy` (remux
/// puro), usa `-c copy` global (ultrarrápido).
pub fn build_remux_args(input: &str, output: &str, report: &CompatReport) -> Vec<String> {
    let mut args = vec!["-y".into(), "-i".into(), input.into()];

    // `-map 0:<index>` por cada stream no-Drop (preserva el orden del original).
    for (idx, action) in &report.actions {
        if !matches!(action, Action::Drop) {
            args.push("-map".into());
            args.push(format!("0:{idx}"));
        }
    }

    if report.all_copy {
        // Remux puro: copiar todos los streams mapeados.
        args.push("-c".into());
        args.push("copy".into());
    } else {
        // Caso mixto: codec por stream individual. `-c:<index> <codec>`.
        // Permite copiar el video y transcodificar solo audio/subs.
        for (idx, action) in &report.actions {
            if let Some(codec) = action.codec_arg() {
                args.push(format!("-c:{idx}").into());
                args.push(codec.into());
            }
        }
    }

    args.push(output.into());
    args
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

    #[test]
    fn build_remux_args_all_copy_usa_c_copy_global() {
        use crate::ffmpeg::compat::Action;
        let report = CompatReport {
            actions: vec![(0, Action::Copy), (1, Action::Copy)],
            needs_video_reencode: false,
            all_copy: true,
        };
        let args = build_remux_args("in.mkv", "out.mp4", &report);
        // Debe mapear ambos streams y usar `-c copy` global.
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:0"));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:1"));
        assert!(args.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
        // No debe haber `-c:0` individual cuando todo es copy.
        assert!(!args.iter().any(|a| a == "-c:0"));
    }

    #[test]
    fn build_remux_args_mixto_codigos_por_stream() {
        use crate::ffmpeg::compat::Action;
        // Video copy (0), audio transcode aac (1), sub mov_text (2), sub drop (3).
        let report = CompatReport {
            actions: vec![
                (0, Action::Copy),
                (1, Action::Transcode("aac")),
                (2, Action::Transcode("mov_text")),
                (3, Action::Drop),
            ],
            needs_video_reencode: false,
            all_copy: false,
        };
        let args = build_remux_args("in.mkv", "out.mp4", &report);
        // El stream dropeado (3) no se mapea.
        assert!(!args.windows(2).any(|w| w[1] == "0:3"));
        // Codecs individuales por stream.
        assert!(args.windows(2).any(|w| w[0] == "-c:0" && w[1] == "copy"));
        assert!(args.windows(2).any(|w| w[0] == "-c:1" && w[1] == "aac"));
        assert!(args.windows(2).any(|w| w[0] == "-c:2" && w[1] == "mov_text"));
    }
}
