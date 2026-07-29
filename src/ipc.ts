// Puente IPC: wrappers tipados alrededor de `invoke` de Tauri.
// Centralizar las llamadas aquí evita errores de tipeo en los nombres de
// comandos y mantiene los tipos sincronizados en un solo lugar.

import { invoke } from "@tauri-apps/api/core";
import type { RemuxPreview, Segment, VideoInfo } from "./types";

export async function analyzeVideo(path: string): Promise<VideoInfo> {
  return await invoke<VideoInfo>("analyze_video", { path });
}

/** Corta todos los `segments` de `input`. `outputContainer`:
 *  - null/"" → preserva el contenedor del input (`-c copy`).
 *  - "mp4"/"mkv"/"ts" → cambia de contenedor (remux per-stream si hace falta). */
export async function cutSegments(
  input: string,
  segments: Segment[],
  outputContainer: string | null
): Promise<string[]> {
  return await invoke<string[]>("cut_segments", {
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
 *  Devuelve la ruta de salida prevista. */
export async function remuxRun(
  input: string,
  targetExt: string
): Promise<string> {
  return await invoke<string>("remux_run", { input, targetExt });
}
