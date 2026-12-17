// Utilidades puras del visor híbrido de vista previa (sin DOM, 100% testeables).

import type { VideoInfo } from "./types";

/** Contenedores que WebView2/Chromium no reproduce nativamente. */
const UNSUPPORTED_NATIVE_CONTAINERS = new Set([
  "ts",
  "m2ts",
  "mts",
  "mpegts",
  "avi",
  "flv",
  "wmv",
  "asf",
  "vob",
  "mpg",
  "mpeg",
  "mxf",
]);

/** Códecs de video que WebView2 prácticamente nunca decodifica de forma nativa. */
const UNSUPPORTED_NATIVE_VIDEO_CODECS = new Set([
  "mpeg1video",
  "mpeg2video",
  "mpeg4",
  "msmpeg4v1",
  "msmpeg4v2",
  "msmpeg4v3",
  "wmv1",
  "wmv2",
  "wmv3",
  "vc1",
  "prores",
  "dnxhd",
  "theora",
  "mjpeg",
  "h263",
  "flv1",
  "rv40",
]);

/** Devuelve true si conviene ir directamente al modo de fotogramas FFmpeg en lugar
 *  de intentar primero el reproductor HTML5 `<video>`. */
export function shouldPreferFrameMode(video: VideoInfo): boolean {
  const ext = video.path.split(".").pop()?.toLowerCase() ?? "";
  const container = video.container.toLowerCase();
  if (UNSUPPORTED_NATIVE_CONTAINERS.has(ext) || UNSUPPORTED_NATIVE_CONTAINERS.has(container)) {
    return true;
  }
  const primaryVideo = video.streams.find((s) => s.codec_type === "video" && !s.attached_pic);
  if (!primaryVideo) return false;
  return UNSUPPORTED_NATIVE_VIDEO_CODECS.has(primaryVideo.codec_name.toLowerCase());
}

/** True si el archivo contiene al menos una pista de video real (excluye carátulas). */
export function hasRealVideoStream(video: VideoInfo): boolean {
  return video.streams.some((s) => s.codec_type === "video" && !s.attached_pic);
}

/** Duración aproximada de 1 fotograma en ms a partir de los FPS del video. */
export function frameStepMs(fps?: number | null): number {
  if (fps && Number.isFinite(fps) && fps > 0 && fps <= 1000) {
    return Math.max(8, Math.min(200, Math.round(1000 / fps)));
  }
  return 33; // ~30 fps por defecto
}

/** Limita un instante en ms al rango válido [0, durationMs]. */
export function clampTimeMs(ms: number, durationMs: number): number {
  if (!Number.isFinite(ms)) return 0;
  const max = Math.max(0, Math.round(durationMs));
  return Math.max(0, Math.min(max, Math.round(ms)));
}

/** Devuelve el keyframe estrictamente anterior a `currentMs` (con tolerancia para
 *  evitar quedarse atascado cuando el cursor ya está sobre un keyframe). */
export function findPrevKeyframe(
  keyframesMs: number[],
  currentMs: number,
  toleranceMs = 40
): number {
  const target = currentMs - toleranceMs;
  let prev = 0;
  for (const k of keyframesMs) {
    if (k < target) {
      prev = k;
    } else {
      break;
    }
  }
  return prev;
}

/** Devuelve el keyframe estrictamente posterior a `currentMs` (o `durationMs` si no hay otro). */
export function findNextKeyframe(
  keyframesMs: number[],
  currentMs: number,
  durationMs: number,
  toleranceMs = 40
): number {
  const target = currentMs + toleranceMs;
  for (const k of keyframesMs) {
    if (k > target) {
      return Math.min(k, durationMs);
    }
  }
  return Math.max(0, durationMs);
}

/** Convierte keyframes a posiciones porcentuales [0..100] para pintar marcas sutiles
 *  en la barra, muestreando uniformemente si hay demasiados. */
export function sampleKeyframeTicks(
  keyframesMs: number[],
  durationMs: number,
  maxTicks = 120
): number[] {
  if (durationMs <= 0 || keyframesMs.length === 0 || maxTicks <= 0) return [];
  const step = keyframesMs.length > maxTicks ? keyframesMs.length / maxTicks : 1;
  const out: number[] = [];
  for (let i = 0; i < keyframesMs.length; i += step) {
    const kf = keyframesMs[Math.floor(i)];
    if (kf >= 0 && kf <= durationMs) {
      out.push((kf / durationMs) * 100);
    }
  }
  return out;
}
