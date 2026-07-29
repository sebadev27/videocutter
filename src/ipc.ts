// Puente IPC: wrappers tipados alrededor de `invoke` de Tauri.
// Centralizar las llamadas aquí evita errores de tipeo en los nombres de
// comandos y mantiene los tipos sincronizados en un solo lugar.

import { invoke } from "@tauri-apps/api/core";
import type { VideoInfo } from "./types";

export async function analyzeVideo(path: string): Promise<VideoInfo> {
  return await invoke<VideoInfo>("analyze_video", { path });
}
