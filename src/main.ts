// Lógica principal del frontend (vanilla TS).
// Mantiene el estado (video cargado + lista de segmentos) y conecta el DOM
// con los comandos Rust vía `ipc.ts`. Sin framework: selectores + eventos.

import { open } from "@tauri-apps/plugin-dialog";
import { analyzeVideo } from "./ipc";
import type { Segment, VideoInfo } from "./types";
import { formatTime, parseTime } from "./time";

// Estado de la app.
let video: VideoInfo | null = null;
const segments: Segment[] = [];

// Los módulos ES (`<script type="module">`) se ejecutan tras parsear el DOM,
// así que NO hace falta esperar a `DOMContentLoaded`: los elementos ya existen.
// Registramos los listeners directamente, con guardas por si faltara alguno.
const openBtn = document.getElementById("open-btn");
const addForm = document.getElementById("add-segment");
openBtn?.addEventListener("click", () => void onOpen());
addForm?.addEventListener("submit", onAddSegment);

async function onOpen(): Promise<void> {
  showLoading(true);
  hideError();
  try {
    const selected = await open({
      multiple: false,
      filters: [
        {
          name: "Video",
          extensions: ["mp4", "mkv", "mov", "avi", "webm", "flv", "ts", "m4v", "wmv", "mpg", "mpeg"],
        },
      ],
    });
    if (!selected) {
      showLoading(false);
      return;
    }
    const path = String(selected);
    video = await analyzeVideo(path);
    renderInfo();
    setHidden("segment-form", false);
    setHidden("segments-section", false);
  } catch (e) {
    showError(String(e));
    resetAfterError();
  } finally {
    showLoading(false);
  }
}

function renderInfo(): void {
  if (!video) return;
  setText("filename", video.path.split(/[\\/]/).pop() || video.path);
  setText("duration", formatTime(video.duration_ms));
  setText("container", video.container || "—");
  setText("keyframes", String(video.keyframes_ms.length));
  setHidden("info", false);

  const streamsEl = document.getElementById("streams");
  if (streamsEl) {
    streamsEl.innerHTML = "";
    for (const s of video.streams) {
      const chip = document.createElement("span");
      chip.className = `chip ${s.codec_type}`;
      const lang = s.language ? ` [${s.language}]` : "";
      chip.textContent = `${s.codec_type}: ${s.codec_name}${lang}`;
      streamsEl.appendChild(chip);
    }
  }
}

function onAddSegment(ev: SubmitEvent): void {
  ev.preventDefault();
  hideFormError();
  if (!video) return;

  const startStr = (document.getElementById("start") as HTMLInputElement).value;
  const endStr = (document.getElementById("end") as HTMLInputElement).value;
  const label = (document.getElementById("label") as HTMLInputElement).value.trim() || null;

  const startMs = parseTime(startStr);
  const endMs = parseTime(endStr);
  if (startMs === null || endMs === null) {
    showFormError("Formato de tiempo inválido. Usa MM:SS.mmm");
    return;
  }
  if (startMs >= endMs) {
    showFormError("El inicio debe ser menor que el fin.");
    return;
  }
  if (endMs > video.duration_ms) {
    showFormError(`El fin excede la duración (${formatTime(video.duration_ms)}).`);
    return;
  }

  segments.push({ start_ms: startMs, end_ms: endMs, label });
  renderSegments();
  showNearestKeyframe(startMs, endMs);

  // Limpia los campos de tiempo.
  (document.getElementById("start") as HTMLInputElement).value = "";
  (document.getElementById("end") as HTMLInputElement).value = "";
  (document.getElementById("start") as HTMLInputElement).focus();
}

function renderSegments(): void {
  const list = document.getElementById("segment-list");
  if (!list) return;
  list.innerHTML = "";
  setText("seg-count", String(segments.length));

  segments.forEach((seg, i) => {
    const li = document.createElement("li");
    li.className = "seg-item";

    const times = document.createElement("span");
    times.className = "times";
    times.textContent = `${formatTime(seg.start_ms)} → ${formatTime(seg.end_ms)}`;

    const dur = document.createElement("span");
    dur.className = "dur";
    dur.textContent = `(${formatTime(seg.end_ms - seg.start_ms)})`;

    const lbl = document.createElement("span");
    lbl.className = "lbl";
    lbl.textContent = seg.label ?? "";

    const del = document.createElement("button");
    del.className = "del secondary";
    del.type = "button";
    del.textContent = "Quitar";
    del.addEventListener("click", () => {
      segments.splice(i, 1);
      renderSegments();
    });

    li.append(times, dur, lbl, del);
    list.appendChild(li);
  });
}

function showNearestKeyframe(startMs: number, endMs: number): void {
  if (!video || video.keyframes_ms.length === 0) return;
  const beforeStart = video.keyframes_ms.filter((k) => k <= startMs).pop() ?? 0;
  const afterEnd = video.keyframes_ms.find((k) => k >= endMs) ?? video.keyframes_ms[video.keyframes_ms.length - 1];
  const hint = document.getElementById("nearest-kf");
  if (!hint) return;
  hint.textContent = `Sin recodificar se cortaría entre keyframes: ${formatTime(beforeStart)} → ${formatTime(afterEnd)} ` +
    `(precisión exacta solo en esos puntos).`;
  hint.classList.remove("hidden");
}

// Helpers null-safe: si un elemento faltara (p.ej. por cache stale del webview),
// no rompen el flujo. `classList.toggle("hidden", hide)` añade/quita la clase.
function setHidden(id: string, hide: boolean): void {
  document.getElementById(id)?.classList.toggle("hidden", hide);
}
function setText(id: string, text: string): void {
  const el = document.getElementById(id);
  if (el) el.textContent = text;
}

function showLoading(on: boolean): void {
  setHidden("loading", !on);
}

function showError(msg: string): void {
  setText("error", msg);
  setHidden("error", false);
}
function hideError(): void {
  setHidden("error", true);
}
function showFormError(msg: string): void {
  setText("form-error", msg);
  setHidden("form-error", false);
}
function hideFormError(): void {
  setHidden("form-error", true);
}

function resetAfterError(): void {
  video = null;
  setHidden("info", true);
  setHidden("segment-form", true);
  setHidden("segments-section", true);
}
