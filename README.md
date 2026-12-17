# VideoCutter

Aplicación de escritorio para Windows que corta y reenvuelve video de forma
**ultrarrápida** con FFmpeg **sin recodificar** (`-c copy`, corte por keyframe).

## Funcionalidades

- **Análisis rápido con `ffprobe`**: duración, contenedor, tamaño, pistas (video/audio/subtítulos) y detección de keyframes.
- **Vista previa híbrida opcional**: panel desplegable (colapsado por defecto para mantener la UI minimalista y carga instantánea) con reproductor HTML5 `<video>` nativo (con audio) y fallback automático a fotogramas con `ffmpeg.exe` para contenedores/códecs no soportados por WebView2; incluye salto por fotograma (`,`/`.`), salto entre keyframes (`Shift+←`/`Shift+→`) y marcado directo de `Inicio` (`I`) y `Fin` (`O`).
- **Corte sin recodificar (`-c copy`)**: preserva todas las pistas de video, audio y subtítulos, con `-movflags +faststart` en salidas MP4/MOV, desduplicación automática de nombres y ajuste a keyframes en 1 clic.
- **Unir en 1 video (`-f concat -c copy`)**: recorta los tramos seleccionados y los concatena en un solo archivo sin recodificar (ideal para quitar anuncios o silencios).
- **Dividir en partes**: divide un archivo en `N` partes iguales o por tamaño máximo en MB con estimación previa y tamaño real al terminar.
- **Cambio de contenedor (`MKV ↔ MP4 ↔ TS`)**: preview de compatibilidad por pista (copiar / transcodificar / descartar, ignorando carátulas embebidas `attached_pic`), tanto al cortar/unir como al convertir el archivo completo.
- **Progreso en vivo y cancelación**: porcentaje y velocidad en tiempo real vía `-progress pipe:1`, botón **Cancelar** (mata FFmpeg y limpia archivos parciales), carpeta de salida opcional y botón **Abrir carpeta**.
- **Arrastrar y soltar**: arrastra videos directamente sobre la ventana abierta o sobre `VideoCutter.exe` ("Abrir con…").

## Stack

- **Backend:** Rust + Tauri v2 (Tokio async + canal `mpsc` secuencial).
- **Frontend:** TypeScript + HTML/CSS vanilla (Vite).
- **Motor:** `ffmpeg.exe` / `ffprobe.exe` empaquetados en `src-tauri/resources/`.
- **Vista previa:** reproductor híbrido ligero (`<video>` vía `assetProtocol` con scope dinámico por archivo + extracción de fotogramas JPEG con FFmpeg).

## Requisitos

- Rust (MSVC toolchain) — https://win.rustup.rs
- Visual Studio Build Tools (workload "Desktop development with C++")
- Node.js 22+ (tests con `node --test` nativo)
- WebView2 Runtime (incluido en Windows 10/11)

## Puesta en marcha

```powershell
# 1. Instalar dependencias JS
npm install

# 2. Descargar binarios (ffmpeg.exe + ffprobe.exe) en src-tauri/resources/
powershell -ExecutionPolicy Bypass -File scripts/fetch-binaries.ps1

# 3. Arrancar en desarrollo
npm run tauri dev

# 4. Ejecutar tests y compilación
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml

# 5. Generar instalador de Windows (NSIS)
npm run tauri build

# 6. O generar paquete portable (.zip sin instalador)
powershell -ExecutionPolicy Bypass -File scripts/build-portable.ps1
```

## Estructura

```
src-tauri/src/
  commands/    handlers IPC (#[tauri::command]): ffprobe, jobs, convert, player
  ffmpeg/      probe, compat, command_builder, runner (progreso), progress, frame
  jobs/        definición de trabajos (Job::Cut / Job::Merge / Job::Remux)
  models/      VideoInfo, StreamInfo, Segment, ExportProfile
  error.rs     AppError + AppResult (thiserror)
src/           frontend (main.ts, viewer.ts, preview.ts, ipc.ts, time.ts, divide.ts, types.ts, styles.css)
tests/         tests unitarios del frontend (node --test)
scripts/       fetch-binaries.ps1, build-portable.ps1
```
