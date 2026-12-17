// Utilidades de tiempo: parsear texto del usuario a ms y formatear ms a texto.
// Acepta "SS", "SS.mmm", "MM:SS(.mmm)" o "HH:MM:SS(.mmm)". Rechaza texto inválido.

const INT_RE = /^\d+$/;
const SEC_RE = /^\d+(?:\.\d+)?$/;

export function parseTime(input: string): number | null {
  const s = input.trim();
  if (!s) return null;

  const parts = s.split(":").map((p) => p.trim());
  if (parts.some((p) => !p)) return null;

  let h = 0;
  let m = 0;
  let sec = 0;

  if (parts.length === 3) {
    if (!INT_RE.test(parts[0]) || !INT_RE.test(parts[1]) || !SEC_RE.test(parts[2])) {
      return null;
    }
    h = parseInt(parts[0], 10);
    m = parseInt(parts[1], 10);
    sec = parseFloat(parts[2]);
    if (m >= 60 || sec >= 60) return null;
  } else if (parts.length === 2) {
    if (!INT_RE.test(parts[0]) || !SEC_RE.test(parts[1])) {
      return null;
    }
    m = parseInt(parts[0], 10);
    sec = parseFloat(parts[1]);
    if (sec >= 60) return null;
  } else if (parts.length === 1) {
    if (!SEC_RE.test(parts[0])) {
      return null;
    }
    sec = parseFloat(parts[0]);
  } else {
    return null;
  }

  const ms = (h * 3600 + m * 60 + sec) * 1000;
  return Number.isFinite(ms) && ms >= 0 ? Math.round(ms) : null;
}

export function formatTime(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return "00:00.000";
  const rounded = Math.round(ms);
  const totalSec = Math.floor(rounded / 1000);
  const msPart = rounded % 1000;
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const pad2 = (n: number) => n.toString().padStart(2, "0");
  const pad3 = (n: number) => n.toString().padStart(3, "0");
  if (h > 0) return `${h}:${pad2(m)}:${pad2(s)}.${pad3(msPart)}`;
  return `${pad2(m)}:${pad2(s)}.${pad3(msPart)}`;
}
