// Controlador del visor híbrido desplegable (HTML5 `<video>` + fallback a fotogramas FFmpeg).
// Colapsado por defecto: no carga el archivo ni lanza FFmpeg hasta que el usuario lo abre.

import { convertFileSrc } from "@tauri-apps/api/core";
import { allowPreviewFile, extractFrame } from "./ipc";
import {
  clampTimeMs,
  findNextKeyframe,
  findPrevKeyframe,
  frameStepMs,
  hasRealVideoStream,
  sampleKeyframeTicks,
  shouldPreferFrameMode,
} from "./preview";
import { formatTime } from "./time";
import type { VideoInfo } from "./types";

type ViewerMode = "idle" | "native" | "frames";

export interface ViewerCallbacks {
  onMarkStart: (ms: number) => void;
  onMarkEnd: (ms: number) => void;
  isModalOpen: () => boolean;
}

export interface HybridViewer {
  setVideo: (info: VideoInfo | null) => void;
  updateKeyframes: (keyframesMs: number[]) => void;
  close: () => void;
}

const NATIVE_LOAD_TIMEOUT_MS = 3000;
const FRAME_SCRUB_DEBOUNCE_MS = 110;
const JUMP_SMALL_MS = 1000;

export function createHybridViewer(callbacks: ViewerCallbacks): HybridViewer {
  const toggleBtn = document.getElementById("preview-toggle-btn") as HTMLButtonElement | null;
  const panel = document.getElementById("viewer-panel");
  const videoEl = document.getElementById("preview-video") as HTMLVideoElement | null;
  const frameEl = document.getElementById("preview-frame") as HTMLImageElement | null;
  const overlayEl = document.getElementById("viewer-overlay");
  const scrubber = document.getElementById("viewer-scrubber") as HTMLInputElement | null;
  const kfMarksEl = document.getElementById("viewer-kf-marks");
  const playBtn = document.getElementById("viewer-play-btn") as HTMLButtonElement | null;
  const muteBtn = document.getElementById("viewer-mute-btn") as HTMLButtonElement | null;
  const prevKfBtn = document.getElementById("viewer-prev-kf-btn") as HTMLButtonElement | null;
  const stepBackBtn = document.getElementById("viewer-step-back-btn") as HTMLButtonElement | null;
  const stepFwdBtn = document.getElementById("viewer-step-fwd-btn") as HTMLButtonElement | null;
  const nextKfBtn = document.getElementById("viewer-next-kf-btn") as HTMLButtonElement | null;
  const timeEl = document.getElementById("viewer-time");
  const modeBadge = document.getElementById("viewer-mode-badge");
  const markStartBtn = document.getElementById("viewer-mark-start-btn") as HTMLButtonElement | null;
  const markEndBtn = document.getElementById("viewer-mark-end-btn") as HTMLButtonElement | null;

  let isOpen = false;
  let mode: ViewerMode = "idle";
  let currentVideo: VideoInfo | null = null;
  let loadedPath: string | null = null;
  let loadSeq = 0;
  let frameSeq = 0;
  let currentMs = 0;
  let isScrubbing = false;
  let frameDebounceTimer: number | null = null;
  let nativeTimeoutTimer: number | null = null;
  let rafId: number | null = null;
  let activeObjectUrl: string | null = null;
  let hasRenderedFrame = false;

  // --- Eventos de controles --------------------------------------------------

  toggleBtn?.addEventListener("click", () => {
    setOpen(!isOpen);
  });

  playBtn?.addEventListener("click", () => togglePlay());
  videoEl?.addEventListener("click", () => togglePlay());
  muteBtn?.addEventListener("click", () => {
    if (!videoEl) return;
    videoEl.muted = !videoEl.muted;
    syncMuteButton();
  });

  stepBackBtn?.addEventListener("click", () => stepBy(-frameStepMs(currentVideo?.fps)));
  stepFwdBtn?.addEventListener("click", () => stepBy(frameStepMs(currentVideo?.fps)));
  prevKfBtn?.addEventListener("click", () => jumpToKeyframe("prev"));
  nextKfBtn?.addEventListener("click", () => jumpToKeyframe("next"));

  markStartBtn?.addEventListener("click", () => {
    if (!currentVideo) return;
    callbacks.onMarkStart(currentMs);
  });
  markEndBtn?.addEventListener("click", () => {
    if (!currentVideo) return;
    callbacks.onMarkEnd(currentMs);
  });

  scrubber?.addEventListener("pointerdown", () => {
    isScrubbing = true;
  });
  scrubber?.addEventListener("pointerup", () => {
    isScrubbing = false;
  });
  scrubber?.addEventListener("input", () => {
    if (!currentVideo || !scrubber) return;
    const ms = clampTimeMs(Number(scrubber.value), currentVideo.duration_ms);
    currentMs = ms;
    updateTimeReadout();
    if (mode === "native" && videoEl) {
      videoEl.currentTime = ms / 1000;
    } else if (mode === "frames") {
      scheduleFrameFetch(ms, FRAME_SCRUB_DEBOUNCE_MS);
    }
  });
  scrubber?.addEventListener("change", () => {
    isScrubbing = false;
    if (!currentVideo || !scrubber) return;
    const ms = clampTimeMs(Number(scrubber.value), currentVideo.duration_ms);
    seekTo(ms, true);
  });

  // --- Eventos del elemento `<video>` nativo ---------------------------------

  videoEl?.addEventListener("loadedmetadata", () => {
    if (mode !== "native" || !currentVideo || !videoEl) return;
    clearNativeTimeout();
    // Si el archivo tiene pista de video pero WebView2 reporta 0x0 (p.ej. MKV HEVC sin codec),
    // hacemos fallback automático al visor de fotogramas FFmpeg.
    if (hasRealVideoStream(currentVideo) && videoEl.videoWidth === 0 && videoEl.videoHeight === 0) {
      enterFrameMode("Códec de video no soportado por el reproductor nativo");
      return;
    }
    setOverlay(null);
    updateTimeReadout();
  });

  videoEl?.addEventListener("canplay", () => {
    if (mode !== "native") return;
    clearNativeTimeout();
    setOverlay(null);
  });

  videoEl?.addEventListener("error", () => {
    if (mode !== "native" || !currentVideo) return;
    clearNativeTimeout();
    if (hasRealVideoStream(currentVideo)) {
      enterFrameMode("Formato no soportado por el reproductor nativo");
    } else {
      setOverlay("Este formato de audio no es compatible con la vista previa.");
    }
  });

  videoEl?.addEventListener("timeupdate", () => {
    if (mode !== "native" || !videoEl || isScrubbing) return;
    syncFromVideoElement();
  });

  videoEl?.addEventListener("play", () => {
    syncPlayButton();
    startRafLoop();
  });

  videoEl?.addEventListener("pause", () => {
    syncPlayButton();
    stopRafLoop();
    if (mode === "native") syncFromVideoElement();
  });

  videoEl?.addEventListener("ended", () => {
    syncPlayButton();
    stopRafLoop();
    if (mode === "native") syncFromVideoElement();
  });

  // --- Atajos de teclado (solo cuando el visor está desplegado) --------------

  document.addEventListener("keydown", (ev) => {
    if (!isOpen || !currentVideo || callbacks.isModalOpen()) return;
    const target = ev.target as HTMLElement | null;
    if (isTextInput(target)) return;

    const onScrubber = target === scrubber;
    if (ev.code === "Space") {
      if (mode === "native") {
        ev.preventDefault();
        togglePlay();
      }
      return;
    }
    if (ev.key === "i" || ev.key === "I") {
      ev.preventDefault();
      callbacks.onMarkStart(currentMs);
      return;
    }
    if (ev.key === "o" || ev.key === "O") {
      ev.preventDefault();
      callbacks.onMarkEnd(currentMs);
      return;
    }
    if (ev.key === ",") {
      ev.preventDefault();
      stepBy(-frameStepMs(currentVideo.fps));
      return;
    }
    if (ev.key === ".") {
      ev.preventDefault();
      stepBy(frameStepMs(currentVideo.fps));
      return;
    }
    if (ev.key === "ArrowLeft") {
      if (onScrubber && !ev.shiftKey) return;
      ev.preventDefault();
      if (ev.shiftKey) {
        jumpToKeyframe("prev");
      } else {
        stepBy(-JUMP_SMALL_MS);
      }
      return;
    }
    if (ev.key === "ArrowRight") {
      if (onScrubber && !ev.shiftKey) return;
      ev.preventDefault();
      if (ev.shiftKey) {
        jumpToKeyframe("next");
      } else {
        stepBy(JUMP_SMALL_MS);
      }
    }
  });

  // --- Funciones internas ----------------------------------------------------

  function isTextInput(el: HTMLElement | null): boolean {
    if (!el) return false;
    const tag = el.tagName;
    if (tag === "TEXTAREA" || tag === "SELECT") return true;
    if (tag === "INPUT") {
      const type = (el as HTMLInputElement).type.toLowerCase();
      return type !== "range" && type !== "checkbox" && type !== "radio" && type !== "button";
    }
    return el.isContentEditable;
  }

  function setOpen(next: boolean): void {
    isOpen = next;
    panel?.classList.toggle("hidden", !isOpen);
    if (toggleBtn) {
      toggleBtn.textContent = isOpen ? "▾ Ocultar vista previa" : "▸ Vista previa";
      toggleBtn.setAttribute("aria-expanded", String(isOpen));
    }
    if (!isOpen) {
      pauseNative();
      clearTimers();
      return;
    }
    if (currentVideo && loadedPath !== currentVideo.path) {
      void loadCurrentVideo();
    }
  }

  async function loadCurrentVideo(): Promise<void> {
    if (!currentVideo) return;
    const target = currentVideo;
    const seq = ++loadSeq;
    loadedPath = target.path;
    currentMs = 0;
    hasRenderedFrame = false;
    clearTimers();
    resetMediaElements();
    configureScrubber(target.duration_ms);
    renderKeyframeMarks(target.keyframes_ms, target.duration_ms);
    updateKeyframeButtons();
    updateTimeReadout();

    if (shouldPreferFrameMode(target) && hasRealVideoStream(target)) {
      enterFrameMode("Vista por fotogramas (contenedor no nativo en WebView2)");
      return;
    }

    // Intentamos primero el reproductor HTML5 `<video>` nativo (fluido + audio).
    mode = "native";
    syncModeControls(null);
    videoEl?.classList.remove("hidden");
    frameEl?.classList.add("hidden");
    setOverlay("Cargando vista previa…");

    try {
      await allowPreviewFile(target.path);
    } catch (e) {
      if (seq !== loadSeq || !isOpen) return;
      if (hasRealVideoStream(target)) {
        enterFrameMode(`Fallback a fotogramas: ${String(e)}`);
      } else {
        setOverlay(`No se pudo cargar la vista previa: ${String(e)}`);
      }
      return;
    }

    if (seq !== loadSeq || !isOpen || !videoEl) return;
    videoEl.src = convertFileSrc(target.path);
    videoEl.load();

    // Watchdog: si WebView2 no dispara ni loadedmetadata ni error en 3 s, pasamos a FFmpeg.
    clearNativeTimeout();
    nativeTimeoutTimer = window.setTimeout(() => {
      if (seq === loadSeq && mode === "native" && currentVideo && videoEl.readyState === 0) {
        if (hasRealVideoStream(currentVideo)) {
          enterFrameMode("El reproductor nativo tardó demasiado; usando fotogramas FFmpeg");
        }
      }
    }, NATIVE_LOAD_TIMEOUT_MS);
  }

  function enterFrameMode(reason: string): void {
    if (!currentVideo) return;
    clearNativeTimeout();
    pauseNative();
    clearNativeSource();
    mode = "frames";
    hasRenderedFrame = false;
    videoEl?.classList.add("hidden");
    frameEl?.classList.remove("hidden");
    syncModeControls(reason);
    scheduleFrameFetch(currentMs, 0);
  }

  function syncModeControls(frameReason: string | null): void {
    const isFrames = mode === "frames";
    playBtn?.classList.toggle("hidden", isFrames);
    muteBtn?.classList.toggle("hidden", isFrames);
    if (modeBadge) {
      if (isFrames) {
        modeBadge.textContent = "Fotogramas";
        modeBadge.title = frameReason ?? "Modo fotogramas con FFmpeg";
        modeBadge.classList.remove("hidden");
      } else {
        modeBadge.textContent = "";
        modeBadge.title = "";
        modeBadge.classList.add("hidden");
      }
    }
    syncPlayButton();
    syncMuteButton();
  }

  function scheduleFrameFetch(ms: number, delayMs: number): void {
    if (frameDebounceTimer !== null) {
      window.clearTimeout(frameDebounceTimer);
      frameDebounceTimer = null;
    }
    if (delayMs <= 0) {
      void fetchFrameAt(ms);
    } else {
      frameDebounceTimer = window.setTimeout(() => {
        frameDebounceTimer = null;
        void fetchFrameAt(ms);
      }, delayMs);
    }
  }

  async function fetchFrameAt(ms: number): Promise<void> {
    if (!currentVideo || !isOpen || mode !== "frames") return;
    const targetPath = currentVideo.path;
    const seq = ++frameSeq;
    if (!hasRenderedFrame) {
      setOverlay("Extrayendo fotograma…");
    } else {
      frameEl?.classList.add("loading-frame");
    }

    try {
      const buf = await extractFrame(targetPath, ms, 960);
      if (seq !== frameSeq || !isOpen || mode !== "frames" || !frameEl) return;
      // Buffer vacío = petición abortada en Rust por otra más reciente.
      if (!buf || buf.byteLength === 0) return;

      const blob = new Blob([buf], { type: "image/jpeg" });
      const nextUrl = URL.createObjectURL(blob);
      const prevUrl = activeObjectUrl;
      activeObjectUrl = nextUrl;

      frameEl.onload = () => {
        if (prevUrl) URL.revokeObjectURL(prevUrl);
      };
      frameEl.src = nextUrl;
      hasRenderedFrame = true;
      frameEl.classList.remove("loading-frame");
      setOverlay(null);
    } catch (e) {
      if (seq !== frameSeq || !isOpen || mode !== "frames") return;
      frameEl?.classList.remove("loading-frame");
      setOverlay(`No se pudo extraer el fotograma: ${String(e)}`);
    }
  }

  function seekTo(ms: number, immediateFrame = false): void {
    if (!currentVideo) return;
    const clamped = clampTimeMs(ms, currentVideo.duration_ms);
    currentMs = clamped;
    if (scrubber) scrubber.value = String(clamped);
    updateTimeReadout();

    if (mode === "native" && videoEl) {
      videoEl.currentTime = clamped / 1000;
    } else if (mode === "frames") {
      scheduleFrameFetch(clamped, immediateFrame ? 0 : FRAME_SCRUB_DEBOUNCE_MS);
    }
  }

  function stepBy(deltaMs: number): void {
    if (!currentVideo) return;
    pauseNative();
    seekTo(currentMs + deltaMs, true);
  }

  function jumpToKeyframe(dir: "prev" | "next"): void {
    if (!currentVideo || currentVideo.keyframes_ms.length === 0) return;
    pauseNative();
    const target =
      dir === "prev"
        ? findPrevKeyframe(currentVideo.keyframes_ms, currentMs)
        : findNextKeyframe(currentVideo.keyframes_ms, currentMs, currentVideo.duration_ms);
    seekTo(target, true);
  }

  function togglePlay(): void {
    if (mode !== "native" || !videoEl) return;
    if (videoEl.paused || videoEl.ended) {
      void videoEl.play().catch(() => {
        // Algunos videos con audio no decodificable pueden rechazar play() si no están silenciados.
        if (videoEl && !videoEl.muted) {
          videoEl.muted = true;
          syncMuteButton();
          void videoEl.play().catch(() => {});
        }
      });
    } else {
      videoEl.pause();
    }
  }

  function pauseNative(): void {
    stopRafLoop();
    if (videoEl && !videoEl.paused) {
      videoEl.pause();
    }
  }

  function clearNativeSource(): void {
    if (!videoEl) return;
    videoEl.removeAttribute("src");
    videoEl.load();
  }

  function resetMediaElements(): void {
    pauseNative();
    clearNativeSource();
    if (frameEl) {
      frameEl.removeAttribute("src");
      frameEl.classList.remove("loading-frame");
      frameEl.classList.add("hidden");
    }
    if (activeObjectUrl) {
      URL.revokeObjectURL(activeObjectUrl);
      activeObjectUrl = null;
    }
    videoEl?.classList.add("hidden");
    setOverlay(null);
  }

  function clearNativeTimeout(): void {
    if (nativeTimeoutTimer !== null) {
      window.clearTimeout(nativeTimeoutTimer);
      nativeTimeoutTimer = null;
    }
  }

  function clearTimers(): void {
    clearNativeTimeout();
    stopRafLoop();
    if (frameDebounceTimer !== null) {
      window.clearTimeout(frameDebounceTimer);
      frameDebounceTimer = null;
    }
  }

  function startRafLoop(): void {
    stopRafLoop();
    const tick = () => {
      if (mode !== "native" || !videoEl || videoEl.paused || videoEl.ended) {
        rafId = null;
        return;
      }
      if (!isScrubbing) {
        syncFromVideoElement();
      }
      rafId = window.requestAnimationFrame(tick);
    };
    rafId = window.requestAnimationFrame(tick);
  }

  function stopRafLoop(): void {
    if (rafId !== null) {
      window.cancelAnimationFrame(rafId);
      rafId = null;
    }
  }

  function syncFromVideoElement(): void {
    if (!videoEl || !currentVideo) return;
    const ms = clampTimeMs(videoEl.currentTime * 1000, currentVideo.duration_ms);
    currentMs = ms;
    if (scrubber) scrubber.value = String(ms);
    updateTimeReadout();
  }

  function syncPlayButton(): void {
    if (!playBtn || !videoEl) return;
    const playing = mode === "native" && !videoEl.paused && !videoEl.ended;
    playBtn.textContent = playing ? "⏸" : "▶";
  }

  function syncMuteButton(): void {
    if (!muteBtn || !videoEl) return;
    muteBtn.textContent = videoEl.muted ? "🔇" : "🔊";
    muteBtn.title = videoEl.muted ? "Activar sonido" : "Silenciar";
  }

  function configureScrubber(durationMs: number): void {
    if (!scrubber) return;
    scrubber.min = "0";
    scrubber.max = String(Math.max(1, Math.round(durationMs)));
    scrubber.value = "0";
    scrubber.disabled = durationMs <= 0;
  }

  function updateTimeReadout(): void {
    if (!timeEl) return;
    const total = currentVideo?.duration_ms ?? 0;
    timeEl.textContent = `${formatTime(currentMs)} / ${formatTime(total)}`;
  }

  function updateKeyframeButtons(): void {
    const hasKfs = !!currentVideo && currentVideo.keyframes_ms.length > 0;
    if (prevKfBtn) prevKfBtn.disabled = !hasKfs;
    if (nextKfBtn) nextKfBtn.disabled = !hasKfs;
  }

  function renderKeyframeMarks(keyframesMs: number[], durationMs: number): void {
    if (!kfMarksEl) return;
    kfMarksEl.innerHTML = "";
    const ticks = sampleKeyframeTicks(keyframesMs, durationMs, 120);
    if (ticks.length === 0) return;
    const frag = document.createDocumentFragment();
    for (const pct of ticks) {
      const tick = document.createElement("span");
      tick.className = "viewer-kf-tick";
      tick.style.left = `${pct.toFixed(2)}%`;
      frag.appendChild(tick);
    }
    kfMarksEl.appendChild(frag);
  }

  function setOverlay(msg: string | null): void {
    if (!overlayEl) return;
    if (!msg) {
      overlayEl.classList.add("hidden");
      overlayEl.textContent = "";
    } else {
      overlayEl.textContent = msg;
      overlayEl.classList.remove("hidden");
    }
  }

  // --- API pública -----------------------------------------------------------

  return {
    setVideo(info: VideoInfo | null): void {
      currentVideo = info;
      loadSeq++;
      frameSeq++;
      loadedPath = null;
      currentMs = 0;
      clearTimers();

      if (!info) {
        mode = "idle";
        setOpen(false);
        resetMediaElements();
        configureScrubber(0);
        renderKeyframeMarks([], 0);
        updateKeyframeButtons();
        updateTimeReadout();
        return;
      }

      configureScrubber(info.duration_ms);
      renderKeyframeMarks(info.keyframes_ms, info.duration_ms);
      updateKeyframeButtons();
      updateTimeReadout();

      // Solo cargamos el reproductor si el usuario tiene la vista previa desplegada.
      if (isOpen) {
        void loadCurrentVideo();
      } else {
        mode = "idle";
        resetMediaElements();
      }
    },

    updateKeyframes(keyframesMs: number[]): void {
      if (!currentVideo) return;
      currentVideo.keyframes_ms = keyframesMs;
      renderKeyframeMarks(keyframesMs, currentVideo.duration_ms);
      updateKeyframeButtons();
    },

    close(): void {
      setOpen(false);
    },
  };
}
