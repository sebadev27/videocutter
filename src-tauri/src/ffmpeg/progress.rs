// === ffmpeg/progress.rs: parsea la salida de progreso de ffmpeg ===
//
// CONCEPTO RUST: iteradores y `Option`.
// ffmpeg escribe su progreso en stderr en líneas tipo:
//   frame=1234 fps=60 ... out_time_ms=12345678 ... speed=2.5x
// Parseamos buscando pares clave=valor. `Option` representa "valor presente o
// ausente" sin recurrir a null; forzamos a tratar el caso `None` explícitamente.
//
// (Implementación real en la Fase 4 con eventos al frontend.)

/// Estado de progreso de un trabajo de ffmpeg en un instante dado.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    pub frame: u64,
    pub fps: f64,
    pub time_ms: u64,
    pub speed: f64,
}

/// Parsea un bloque de stderr de ffmpeg y devuelve el progreso actual.
/// Devuelve `None` si el bloque no contiene `out_time_ms` (aún no hay dato).
pub fn parse_progress(stderr_chunk: &str) -> Option<Progress> {
    let mut p = Progress::default();
    let mut got_time = false;

    // `lines()` devuelve un iterador perezoso sobre las líneas del string.
    for line in stderr_chunk.lines() {
        // `split_whitespace` itera palabras separadas por espacios.
        for tok in line.split_whitespace() {
            let mut parts = tok.split('=');
            let key = parts.next().unwrap_or("");
            let val = parts.next().unwrap_or("");
            match key {
                "frame" => p.frame = val.parse().unwrap_or(0),
                "fps" => p.fps = val.parse().unwrap_or(0.0),
                "out_time_ms" => {
                    p.time_ms = val.parse::<u64>().unwrap_or(0);
                    got_time = true;
                }
                "speed" => {
                    // "2.5x" -> 2.5
                    let trimmed = val.trim_end_matches('x');
                    p.speed = trimmed.parse().unwrap_or(0.0);
                }
                _ => {}
            }
        }
    }

    if got_time { Some(p) } else { None }
}
