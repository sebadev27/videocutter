// === ffmpeg/command_builder.rs: genera los argumentos para ffmpeg ===
//
// CONCEPTO RUST: `match` exhaustivo sobre enums.
// Al hacer `match` sobre `ExportProfile`, el compilador nos obliga a cubrir
// TODAS las variantes. Si añadimos una nueva en el futuro, el compilador nos
// avisará de todos los `match` que falten por actualizar. Esto evita bugs.
//
// (Implementación real en la Fase 3.)

use std::collections::HashSet;

use crate::ffmpeg::compat::CompatReport;
use crate::models::{ExportProfile, Segment};

/// Devuelve los argumentos CLI de ffmpeg para cortar `segment` según `profile`.
/// Mapea todas las pistas de video, audio y subtítulos (`-map 0:v? -map 0:a? -map 0:s?`)
/// para no perder pistas secundarias en archivos multi-audio/sub.
pub fn build_cut_args(
    input: &str,
    output: &str,
    segment: &Segment,
    profile: &ExportProfile,
) -> Vec<String> {
    // `-y` sobrescribe el archivo de salida si existe; `-ss` antes de `-i`
    // busca rápido por keyframe; `-map 0:v?/a?/s?` preserva todas las pistas.
    let mut args = vec![
        "-y".into(),
        "-ss".into(),
        secs_from_ms(segment.start_ms),
        "-to".into(),
        secs_from_ms(segment.end_ms),
        "-i".into(),
        input.into(),
        "-map".into(),
        "0:v?".into(),
        "-map".into(),
        "0:a?".into(),
        "-map".into(),
        "0:s?".into(),
    ];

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
    append_container_flags(&mut args, output);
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

    // Mapea solo los streams no-Drop y aplica codecs usando el índice de SALIDA
    // secuencial (0, 1, 2...), que es el que FFmpeg espera en `-c:<out_idx>`.
    append_report_stream_args(&mut args, report);

    args.push("-avoid_negative_ts".into());
    args.push("make_zero".into());
    append_container_flags(&mut args, output);
    args.push(output.into());
    args
}

/// Añade flags específicos del contenedor de salida.
/// Para MP4/M4V/MOV añade `-movflags +faststart` para mover el átomo `moov`
/// al inicio (mejor reproducción inmediata y streaming).
fn append_container_flags(args: &mut Vec<String>, output: &str) {
    let ext = std::path::Path::new(output)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    if matches!(ext.as_deref(), Some("mp4" | "m4v" | "mov")) {
        args.push("-movflags".into());
        args.push("+faststart".into());
    }
}

/// Añade `-map 0:<in_idx>` y `-c copy` o `-c:<out_idx> <codec>` según `report`.
/// IMPORTANTE: cuando se descarta un stream (`Action::Drop`), los índices de
/// entrada y salida divergen; por eso `-c:<out_idx>` usa un contador propio.
fn append_report_stream_args(args: &mut Vec<String>, report: &CompatReport) {
    let mut mapped: Vec<&'static str> = Vec::new();
    for (in_idx, action) in &report.actions {
        if let Some(codec) = action.codec_arg() {
            args.push("-map".into());
            args.push(format!("0:{in_idx}"));
            mapped.push(codec);
        }
    }

    if report.all_copy {
        args.push("-c".into());
        args.push("copy".into());
    } else {
        for (out_idx, codec) in mapped.into_iter().enumerate() {
            args.push(format!("-c:{out_idx}"));
            args.push(codec.into());
        }
    }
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

/// Resuelve la carpeta destino: si `output_dir` viene definida y no vacía, la usa;
/// en caso contrario usa la carpeta del archivo de entrada.
fn resolve_output_dir<'a>(input: &'a str, output_dir: Option<&'a str>) -> &'a std::path::Path {
    if let Some(dir) = output_dir.map(str::trim).filter(|s| !s.is_empty()) {
        return std::path::Path::new(dir);
    }
    std::path::Path::new(input)
        .parent()
        .unwrap_or_else(|| std::path::Path::new(""))
}

/// Construye la ruta de salida automática para un segmento, preservando
/// la extensión del input. Delega en `build_output_path_with_ext`.
#[allow(dead_code)]
pub fn build_output_path(input: &str, segment: &Segment, index: usize) -> String {
    let ext = std::path::Path::new(input)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    build_output_path_with_ext(input, segment, index, &ext, None)
}

/// Igual que `build_output_path` pero permite forzar la extensión de salida
/// (`ext` sin punto) y una carpeta destino opcional (`output_dir`).
pub fn build_output_path_with_ext(
    input: &str,
    segment: &Segment,
    index: usize,
    ext: &str,
    output_dir: Option<&str>,
) -> String {
    let path = std::path::Path::new(input);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let parent = resolve_output_dir(input, output_dir);
    let ext_clean = ext.trim_start_matches('.').to_ascii_lowercase();

    let suffix = match &segment.label {
        Some(l) if !l.trim().is_empty() => {
            let s = sanitize_label(l.trim());
            if s.is_empty() {
                format!("seg{}", index + 1)
            } else {
                s
            }
        }
        _ => format!("seg{}", index + 1),
    };
    let name = format!("{stem}_{suffix}.{ext_clean}");
    parent.join(name).to_string_lossy().into_owned()
}

/// Normaliza una ruta para comparaciones de colisión (Windows es case-insensitive
/// y puede mezclar `/` y `\`).
fn normalize_path_key(p: &str) -> String {
    p.replace('\\', "/").to_ascii_lowercase()
}

/// Igual que `build_output_path_with_ext`, pero evita colisiones dentro de un
/// lote de segmentos (p.ej. dos segmentos con la misma etiqueta) y nunca
/// devuelve la misma ruta que `input` (comparación case-insensitive y normalizada).
pub fn build_unique_output_path_with_ext(
    input: &str,
    segment: &Segment,
    index: usize,
    ext: &str,
    output_dir: Option<&str>,
    used_keys: &mut HashSet<String>,
) -> String {
    let base = build_output_path_with_ext(input, segment, index, ext, output_dir);
    let input_key = normalize_path_key(input);
    let base_key = normalize_path_key(&base);

    if base_key != input_key && used_keys.insert(base_key) {
        return base;
    }

    let p = std::path::Path::new(&base);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let parent = p.parent().unwrap_or_else(|| std::path::Path::new(""));
    let ext_clean = ext.trim_start_matches('.').to_ascii_lowercase();

    let mut n = 2usize;
    loop {
        let candidate = parent
            .join(format!("{stem}_{n}.{ext_clean}"))
            .to_string_lossy()
            .into_owned();
        let key = normalize_path_key(&candidate);
        if key != input_key && used_keys.insert(key) {
            return candidate;
        }
        n += 1;
    }
}

/// Construye la ruta de salida para un remux: carpeta destino (o la del input)
/// y mismo stem, con la extensión `target_ext`. Si coincidiera con `input`, añade `_remux`.
pub fn build_remux_output_path(
    input: &str,
    target_ext: &str,
    output_dir: Option<&str>,
) -> String {
    let path = std::path::Path::new(input);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let parent = resolve_output_dir(input, output_dir);
    let ext_clean = target_ext.trim_start_matches('.').to_ascii_lowercase();
    let candidate = parent
        .join(format!("{stem}.{ext_clean}"))
        .to_string_lossy()
        .into_owned();
    if normalize_path_key(&candidate) == normalize_path_key(input) {
        parent
            .join(format!("{stem}_remux.{ext_clean}"))
            .to_string_lossy()
            .into_owned()
    } else {
        candidate
    }
}

/// Construye la ruta de salida al unir múltiples segmentos en un solo video
/// (`{stem}_unido.{ext}`). Nunca sobrescribe `input`.
pub fn build_merge_output_path(
    input: &str,
    ext: &str,
    output_dir: Option<&str>,
) -> String {
    let path = std::path::Path::new(input);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("video");
    let parent = resolve_output_dir(input, output_dir);
    let ext_clean = ext.trim_start_matches('.').to_ascii_lowercase();
    let candidate = parent
        .join(format!("{stem}_unido.{ext_clean}"))
        .to_string_lossy()
        .into_owned();
    if normalize_path_key(&candidate) == normalize_path_key(input) {
        parent
            .join(format!("{stem}_unido_2.{ext_clean}"))
            .to_string_lossy()
            .into_owned()
    } else {
        candidate
    }
}

/// Construye los argumentos para concatenar partes ya cortadas mediante el
/// demuxer `concat` de FFmpeg sin recodificar (`-c copy`), preservando pistas
/// de video/audio/subtítulos y aplicando `+faststart` en MP4/MOV.
pub fn build_concat_args(list_file: &str, output: &str) -> Vec<String> {
    let mut args = vec![
        "-y".into(),
        "-f".into(),
        "concat".into(),
        "-safe".into(),
        "0".into(),
        "-i".into(),
        list_file.into(),
        "-map".into(),
        "0:v?".into(),
        "-map".into(),
        "0:a?".into(),
        "-map".into(),
        "0:s?".into(),
        "-c".into(),
        "copy".into(),
    ];
    append_container_flags(&mut args, output);
    args.push(output.into());
    args
}

/// Formatea el contenido del archivo de lista para el demuxer `concat` de FFmpeg,
/// normalizando separadores a `/` y escapando comillas simples.
pub fn format_concat_list(part_paths: &[String]) -> String {
    let mut out = String::new();
    for p in part_paths {
        let escaped = p.replace('\\', "/").replace('\'', "'\\''");
        out.push_str(&format!("file '{escaped}'\n"));
    }
    out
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
/// el codec por índice de salida secuencial `-c:<out_idx>`. Si todo es `Copy`
/// (remux puro), usa `-c copy` global (ultrarrápido).
pub fn build_remux_args(input: &str, output: &str, report: &CompatReport) -> Vec<String> {
    let mut args = vec!["-y".into(), "-i".into(), input.into()];
    append_report_stream_args(&mut args, report);
    append_container_flags(&mut args, output);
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
    fn build_output_path_sin_label_usa_seg_n() {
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

    #[test]
    fn build_remux_args_stream_dropeado_en_medio_reindexa_c_salida() {
        use crate::ffmpeg::compat::Action;
        // Stream 0 Copy -> salida 0
        // Stream 1 Drop -> omitido
        // Stream 2 Transcode(aac) -> salida 1 (NO -c:2!)
        // Stream 3 Copy -> salida 2 (NO -c:3!)
        let report = CompatReport {
            actions: vec![
                (0, Action::Copy),
                (1, Action::Drop),
                (2, Action::Transcode("aac")),
                (3, Action::Copy),
            ],
            needs_video_reencode: false,
            all_copy: false,
        };
        let args = build_remux_args("in.mkv", "out.mp4", &report);
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:0"));
        assert!(!args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:1"));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:2"));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:3"));

        assert!(args.windows(2).any(|w| w[0] == "-c:0" && w[1] == "copy"));
        assert!(args.windows(2).any(|w| w[0] == "-c:1" && w[1] == "aac"));
        assert!(args.windows(2).any(|w| w[0] == "-c:2" && w[1] == "copy"));
        assert!(!args.iter().any(|a| a == "-c:3"));
    }

    #[test]
    fn build_cut_remux_args_incluye_tiempos_y_reindexa() {
        use crate::ffmpeg::compat::Action;
        let report = CompatReport {
            actions: vec![
                (0, Action::Drop),
                (1, Action::Copy),
                (2, Action::Transcode("aac")),
            ],
            needs_video_reencode: false,
            all_copy: false,
        };
        let args = build_cut_remux_args("in.mkv", "out.mp4", &seg(2_000, 8_500), &report);
        assert!(args.windows(2).any(|w| w[0] == "-ss" && w[1] == "00:00:02.000"));
        assert!(args.windows(2).any(|w| w[0] == "-to" && w[1] == "00:00:08.500"));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:1"));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:2"));
        assert!(args.windows(2).any(|w| w[0] == "-c:0" && w[1] == "copy"));
        assert!(args.windows(2).any(|w| w[0] == "-c:1" && w[1] == "aac"));
        assert!(args.windows(2).any(|w| w[0] == "-avoid_negative_ts" && w[1] == "make_zero"));
    }

    #[test]
    fn build_unique_output_path_desduplica_etiquetas_iguales() {
        let mut used = HashSet::new();
        let mut s1 = seg(0, 1_000);
        s1.label = Some("clip".into());
        let mut s2 = seg(1_000, 2_000);
        s2.label = Some("clip".into());

        let o1 = build_unique_output_path_with_ext("C:/v/peli.mp4", &s1, 0, "mp4", None, &mut used);
        let o2 = build_unique_output_path_with_ext("C:/v/peli.mp4", &s2, 1, "mp4", None, &mut used);
        assert!(o1.ends_with("peli_clip.mp4"), "got: {o1}");
        assert!(o2.ends_with("peli_clip_2.mp4"), "got: {o2}");
        assert_ne!(o1.to_ascii_lowercase(), o2.to_ascii_lowercase());
    }

    #[test]
    fn build_output_path_respeta_carpeta_destino() {
        let o = build_output_path_with_ext("C:/origen/peli.mp4", &seg(0, 1_000), 0, "mkv", Some("D:/salida"));
        assert!(o.starts_with("D:/salida"), "got: {o}");
        assert!(o.ends_with("peli_seg1.mkv"), "got: {o}");
    }

    #[test]
    fn build_remux_output_path_evita_sobrescribir_input_case_insensitive() {
        let out = build_remux_output_path("C:/v/VIDEO.MP4", "mp4", None);
        assert!(out.ends_with("VIDEO_remux.mp4"), "got: {out}");
    }

    #[test]
    fn build_merge_y_concat_args_son_correctos() {
        let out = build_merge_output_path("C:/v/peli.mkv", "mp4", Some("D:/export"));
        assert!(out.starts_with("D:/export"), "got: {out}");
        assert!(out.ends_with("peli_unido.mp4"), "got: {out}");

        let list = format_concat_list(&[
            "C:\\tmp\\part_0000.mp4".into(),
            "C:\\tmp\\it's_part_0001.mp4".into(),
        ]);
        assert!(list.contains("file 'C:/tmp/part_0000.mp4'\n"));
        assert!(list.contains("file 'C:/tmp/it'\\''s_part_0001.mp4'\n"));

        let args = build_concat_args("C:/tmp/list.txt", &out);
        assert!(args.windows(2).any(|w| w[0] == "-f" && w[1] == "concat"));
        assert!(args.windows(2).any(|w| w[0] == "-safe" && w[1] == "0"));
        assert!(args.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"));
        assert!(args.windows(2).any(|w| w[0] == "-movflags" && w[1] == "+faststart"));
    }

    #[test]
    fn faststart_se_agrega_solo_para_mp4_y_mov() {
        let mp4_args = build_cut_args("in.mkv", "out.mp4", &seg(0, 1_000), &ExportProfile::Copy);
        assert!(mp4_args.windows(2).any(|w| w[0] == "-movflags" && w[1] == "+faststart"));

        let mkv_args = build_cut_args("in.mkv", "out.mkv", &seg(0, 1_000), &ExportProfile::Copy);
        assert!(!mkv_args.iter().any(|a| a == "-movflags"));
    }
}
