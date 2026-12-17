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

/** Corta todos los `segments` de `input`. `outputContainer`:
 *  - null/"" → preserva el contenedor del input (`-c copy`).
 *  - "mp4"/"mkv"/"ts" → cambia de contenedor (remux per-stream si hace falta). */
export async function cutSegments(
  input: string,
  segments: Segment[],
  outputContainer: string | null
): Promise<QueuedJob[]> {
  return await invoke<QueuedJob[]>("cut_segments", {
    input,
    segments,
    outputContainer: outputContainer ?? null,
  });
}

/** Devuelve un preview de qué pasaría al reenvolver `input` a `targetExt`.
 *  No ejecuta ffmpeg. */
export async function remuxPreview(
  input: string,
  targetExt: string
): Promise<RemuxPreview> {
  return await invoke<RemuxPreview>("remux_preview", { input, targetExt });
}

/** Ejecuta el remux de `input` a `targetExt` (archivo entero, sin cortar).
 *  Devuelve el trabajo encolado (`job_id` + ruta de salida prevista). */
export async function remuxRun(
  input: string,
  targetExt: string
): Promise<QueuedJob> {
  return await invoke<QueuedJob>("remux_run", { input, targetExt });
}
