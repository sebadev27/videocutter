// Utilidades de tiempo: parsear texto del usuario a ms y formatear ms a texto.
// Acepta "SS.mmm", "MM:SS.mmm", "HH:MM:SS.mmm" o un entero en milisegundos.

export function parseTime(input: string): number | null {
  const s = input.trim();
  if (!s) return null;

  // Entero puro → milisegundos.
  if (/^\d+$/.test(s)) return parseInt(s, 10);

  const parts = s.split(":").map((p) => p.trim());
  let h = 0;
  let m = 0;
  let sec = 0;

  if (parts.length === 3) {
    h = parseInt(parts[0], 10) || 0;
    m = parseInt(parts[1], 10) || 0;
    sec = parseFloat(parts[2]) || 0;
  } else if (parts.length === 2) {
    m = parseInt(parts[0], 10) || 0;
    sec = parseFloat(parts[1]) || 0;
  } else if (parts.length === 1) {
    sec = parseFloat(parts[0]) || 0;
  } else {
    return null;
  }

  const ms = (h * 3600 + m * 60 + sec) * 1000;
  return Number.isFinite(ms) && ms >= 0 ? Math.round(ms) : null;
}

export function formatTime(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return "00:00.000";
  const totalSec = Math.floor(ms / 1000);
  const msPart = ms % 1000;
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const pad2 = (n: number) => n.toString().padStart(2, "0");
  const pad3 = (n: number) => n.toString().padStart(3, "0");
  if (h > 0) return `${h}:${pad2(m)}:${pad2(s)}.${pad3(msPart)}`;
  return `${pad2(m)}:${pad2(s)}.${pad3(msPart)}`;
}
