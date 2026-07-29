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
///   ffmpeg -ss <start> -to <end> -i input -c copy -avoid_negative_ts make_zero output
pub fn build_cut_args(
    input: &str,
    output: &str,
    segment: &Segment,
    profile: &ExportProfile,
) -> Vec<String> {
    let mut args = Vec::new();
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
