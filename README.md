# VideoCutter

Aplicación de escritorio para Windows que corta video de forma **ultrarrápida**
con FFmpeg **sin recodificar** (`-c copy`, corte por keyframe). La recodificación
(H.264 / H.265 / AV1) es opcional y solo cuando hace falta.

## Stack

- **Backend:** Rust + Tauri v2 (async con tokio).
- **Frontend:** TypeScript + HTML/CSS (vanilla, vía Vite).
- **Motor:** FFmpeg / ffprobe empaquetados.
- **Reproductor (fase 6):** libmpv embebido vía `libmpv-rs`.
- **Distribución:** portable `.zip` en español.

## Requisitos

- Rust (MSVC toolchain) — https://win.rustup.rs
- Visual Studio Build Tools (workload "Desktop development with C++")
- Node.js 20+
- WebView2 Runtime (incluido en Windows 10/11)

## Puesta en marcha

```powershell
# 1. Instalar dependencias JS
npm install

# 2. Descargar binarios (ffmpeg.exe + ffprobe.exe) en src-tauri/resources/
pwsh -File scripts/fetch-binaries.ps1

# 3. Arrancar en desarrollo
npm run tauri dev
```

## Estructura

```
src-tauri/src/
  commands/    handlers IPC expuestos al frontend (#[tauri::command])
  ffmpeg/      wrapper: command_builder, runner (tokio), progress parser
  jobs/        cola secuencial de cortes + SegmentManager
  models/      VideoInfo, Segment, ExportProfile
  player/      wrapper libmpv (fase 6)
  error.rs     AppError + AppResult (thiserror)
src/            frontend (TS/HTML/CSS)
scripts/        fetch-binaries.ps1
```

## Estado

Fase 0 (scaffold + estructura + binarios) completada. Próximo: Fase 1
(analizar video con ffprobe).
