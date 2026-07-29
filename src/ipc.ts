// Puente IPC: wrappers tipados alrededor de `invoke` de Tauri.
// Centralizar las llamadas aquí evita errores de tipeo en los nombres de
// comandos y mantiene los tipos sincronizados en un solo lugar.

import { invoke } from "@tauri-apps/api/core";
import type { Segment, VideoInfo } from "./types";

export async function analyzeVideo(path: string): Promise<VideoInfo> {
  return await invoke<VideoInfo>("analyze_video", { path });
}

/** Corta todos los `segments` de `input` sin recodificar.
 *  Devuelve las rutas de salida previstas (en el mismo orden). */
export async function cutSegments(
  input: string,
  segments: Segment[]
): Promise<string[]> {
  return await invoke<string[]>("cut_segments", { input, segments });
}
