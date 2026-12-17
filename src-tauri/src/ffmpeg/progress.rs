// === ffmpeg/progress.rs: parsea la salida de `-progress pipe:1` de ffmpeg ===
//
// NOTA IMPORTANTE DE FFMPEG:
// En la salida de `-progress`, tanto `out_time_us` como `out_time_ms` están en
// **microsegundos** (no milisegundos). Aquí dividimos por 1000 para devolver
// milisegundos reales en `Progress::time_ms`.

/// Estado de progreso de un trabajo de ffmpeg en un instante dado.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    pub frame: u64,
    pub fps: f64,
    pub time_ms: u64,
    pub speed: f64,
}

impl Progress {
    /// Porcentaje completado acotado a [0.0, 100.0] dado `total_ms`.
    pub fn percent(&self, total_ms: u64) -> f64 {
        if total_ms == 0 {
            return 0.0;
        }
        ((self.time_ms as f64 / total_ms as f64) * 100.0).clamp(0.0, 100.0)
    }
}

/// Parsea un bloque `key=value` de `-progress` de ffmpeg y devuelve el progreso.
/// Devuelve `None` si el bloque aún no contiene un timestamp válido.
pub fn parse_progress(block: &str) -> Option<Progress> {
    let mut p = Progress::default();
    let mut got_time = false;

    for line in block.lines() {
        for tok in line.split_whitespace() {
            let Some((key, val)) = tok.split_once('=') else {
                continue;
            };
            let val = val.trim();
            if val.is_empty() || val.eq_ignore_ascii_case("N/A") {
                continue;
            }
            match key {
                "frame" => {
                    if let Ok(v) = val.parse::<u64>() {
                        p.frame = v;
                    }
                }
                "fps" => {
                    if let Ok(v) = val.parse::<f64>() {
                        if v.is_finite() && v >= 0.0 {
                            p.fps = v;
                        }
                    }
                }
                // En FFmpeg ambos campos vienen en microsegundos.
                "out_time_us" | "out_time_ms" => {
                    if let Ok(us) = val.parse::<i64>() {
                        if us >= 0 {
                            p.time_ms = (us / 1000) as u64;
                            got_time = true;
                        }
                    }
                }
                "speed" => {
                    let trimmed = val.trim_end_matches('x');
                    if let Ok(v) = trimmed.parse::<f64>() {
                        if v.is_finite() && v >= 0.0 {
                            p.speed = v;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if got_time { Some(p) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_progress_convierte_microsegundos_a_milisegundos() {
        let block = "\
frame=150
fps=60.5
out_time_us=2500000
out_time_ms=2500000
speed=4.2x
progress=continue
";
        let p = parse_progress(block).expect("debe parsear");
        assert_eq!(p.frame, 150);
        assert!((p.fps - 60.5).abs() < 1e-6);
        assert_eq!(p.time_ms, 2_500);
        assert!((p.speed - 4.2).abs() < 1e-6);
        assert!((p.percent(5_000) - 50.0).abs() < 1e-6);
    }

    #[test]
    fn parse_progress_ignora_na_y_acota_porcentaje() {
        let na_block = "frame=0\nout_time_ms=N/A\nspeed=N/A\nprogress=continue\n";
        assert!(parse_progress(na_block).is_none());

        let over = Progress {
            time_ms: 12_000,
            ..Default::default()
        };
        assert_eq!(over.percent(10_000), 100.0);
        assert_eq!(over.percent(0), 0.0);
    }
}
