// Puente IPC: wrappers tipados alrededor de `invoke` de Tauri.
// Centralizar las llamadas aquí evita errores de tipeo en los nombres de
// comandos y mantiene los tipos sincronizados en un solo lugar.

import { invoke } from "@tauri-apps/api/core";
import type { QueuedJob, RemuxPreview, Segment, VideoInfo } from "./types";

export async function analyzeVideo(path: string): Promise<VideoInfo> {
  return await invoke<VideoInfo>("analyze_video", { path });
}

/** Escanea keyframes en segundo plano sin bloquear la apertura del video. */
export async function loadKeyframes(path: string): Promise<number[]> {
  return await invoke<number[]>("load_keyframes", { path });
}

/** Devuelve el archivo pasado al arrancar la app (drag sobre .exe / "Abrir con"), si hubo uno. */
export async function takeInitialFile(): Promise<string | null> {
  return await invoke<string | null>("take_initial_file");
}

/** Corta todos los `segments` de `input` en archivos separados. */
export async function cutSegments(
  input: string,
  segments: Segment[],
  outputContainer: string | null,
  outputDir: string | null
): Promise<QueuedJob[]> {
  return await invoke<QueuedJob[]>("cut_segments", {
    input,
    segments,
    outputContainer: outputContainer ?? null,
    outputDir: outputDir ?? null,
  });
}

/** Corta todos los `segments` y los une en un único archivo (`-f concat -c copy`). */
export async function mergeSegments(
  input: string,
  segments: Segment[],
  outputContainer: string | null,
  outputDir: string | null
): Promise<QueuedJob> {
  return await invoke<QueuedJob>("merge_segments", {
    input,
    segments,
    outputContainer: outputContainer ?? null,
    outputDir: outputDir ?? null,
  });
}

/** Cancela el proceso de FFmpeg activo y cualquier trabajo pendiente en cola. */
export async function cancelJobs(): Promise<void> {
  await invoke<void>("cancel_jobs");
}

/** Devuelve un preview de qué pasaría al reenvolver `input` a `targetExt`.
 *  No ejecuta ffmpeg. */
export async function remuxPreview(
  input: string,
  targetExt: string,
  outputDir: string | null
): Promise<RemuxPreview> {
  return await invoke<RemuxPreview>("remux_preview", {
    input,
    targetExt,
    outputDir: outputDir ?? null,
  });
}

/** Ejecuta el remux de `input` a `targetExt` (archivo entero, sin cortar).
 *  Devuelve el trabajo encolado (`job_id` + ruta de salida prevista). */
export async function remuxRun(
  input: string,
  targetExt: string,
  outputDir: string | null
): Promise<QueuedJob> {
  return await invoke<QueuedJob>("remux_run", {
    input,
    targetExt,
    outputDir: outputDir ?? null,
  });
}

/** Autoriza el archivo `path` en el assetProtocol de Tauri para reproducirlo en `<video>`. */
export async function allowPreviewFile(path: string): Promise<void> {
  await invoke<void>("allow_preview_file", { path });
}

/** Extrae un fotograma JPEG de `path` en `timeMs` (fallback FFmpeg).
 *  Devuelve un ArrayBuffer vacío si la petición fue cancelada por otra más reciente. */
export async function extractFrame(
  path: string,
  timeMs: number,
  maxWidth = 960
): Promise<ArrayBuffer> {
  return await invoke<ArrayBuffer>("extract_frame", {
    path,
    timeMs: Math.max(0, Math.round(timeMs)),
    maxWidth,
  });
}
