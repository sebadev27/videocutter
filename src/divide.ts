// Utilidades puras para dividir videos y estimar/formatear tamaños.
// Separadas de main.ts para poder testearlas directamente sin DOM.

import type { Segment } from "./types";

export const MAX_DIVIDE_PARTS = 200;

export type DivideMode = "count" | "size";

/** Estima el tamaño de salida para `-c copy`: bitrate se preserva, luego
 *  tamaño ≈ (duración_segmento / duración_total) × tamaño_input. */
export function estimateSegmentBytes(
  startMs: number,
  endMs: number,
  totalDurationMs: number,
  totalSizeBytes: number
): number | undefined {
  if (totalDurationMs <= 0 || totalSizeBytes <= 0) return undefined;
  const segDur = Math.max(0, endMs - startMs);
  return Math.round((segDur / totalDurationMs) * totalSizeBytes);
}

/** Formatea bytes a "1.2 MB" / "850 KB" / "1.4 GB". */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 KB";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return i === 0 ? `${Math.round(v)} B` : `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

/** Calcula el número de partes N según modo ("count" o "size" en MB). */
export function computePartCount(
  mode: DivideMode,
  value: number,
  totalSizeBytes: number
): number {
  if (!Number.isFinite(value) || value <= 0) return 1;
  if (mode === "count") {
    return Math.max(1, Math.floor(value));
  }
  const targetBytes = value * 1024 * 1024;
  if (targetBytes <= 0 || totalSizeBytes <= 0) return 1;
  return Math.max(1, Math.ceil(totalSizeBytes / targetBytes));
}

/** Genera N segmentos contiguos que cubren [0, totalDurationMs] con etiquetas "parte 1..N". */
export function splitDurationIntoSegments(totalDurationMs: number, n: number): Segment[] {
  if (totalDurationMs <= 0 || n <= 0) return [];
  const part = totalDurationMs / n;
  const out: Segment[] = [];
  for (let i = 0; i < n; i++) {
    const start_ms = Math.round(part * i);
    const end_ms = i === n - 1 ? totalDurationMs : Math.round(part * (i + 1));
    if (end_ms <= start_ms) continue;
    out.push({ start_ms, end_ms, label: `parte ${i + 1}` });
  }
  return out;
}

/** Calcula los keyframes envolventes para un corte `-c copy`:
 *  - `beforeStart`: último keyframe <= startMs (o 0 si no hay ninguno).
 *  - `afterEnd`: primer keyframe >= endMs (o `durationMs` / último keyframe). */
export function findNearestKeyframes(
  keyframesMs: number[],
  startMs: number,
  endMs: number,
  durationMs?: number
): { beforeStart: number; afterEnd: number } | null {
  if (keyframesMs.length === 0) return null;
  let beforeStart = 0;
  for (const k of keyframesMs) {
    if (k <= startMs) beforeStart = k;
    else break;
  }
  const foundEnd = keyframesMs.find((k) => k >= endMs);
  const fallbackEnd =
    durationMs !== undefined && durationMs > keyframesMs[keyframesMs.length - 1]
      ? durationMs
      : keyframesMs[keyframesMs.length - 1];
  const afterEnd = foundEnd ?? fallbackEnd;
  return { beforeStart, afterEnd };
}
