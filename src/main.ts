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

// Helper de acceso al DOM. `as T` porque sabemos que los IDs existen en el HTML.
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

window.addEventListener("DOMContentLoaded", () => {
  $("#open-btn").addEventListener("click", onOpen);
  $("#add-segment").addEventListener("submit", onAddSegment);
});

async function onOpen(): Promise<void> {
  const selected = await open({
    multiple: false,
    filters: [
      {
        name: "Video",
        extensions: ["mp4", "mkv", "mov", "avi", "webm", "flv", "ts", "m4v", "wmv", "mpg", "mpeg"],
      },
    ],
  });
  if (!selected) return;

  const path = String(selected);
  showLoading(true);
  hideError();
  try {
    video = await analyzeVideo(path);
    renderInfo();
    $("#segment-form").classList.remove("hidden");
    $("#segments-section").classList.remove("hidden");
  } catch (e) {
    showError(String(e));
    resetAfterError();
  } finally {
    showLoading(false);
  }
}

function renderInfo(): void {
  if (!video) return;
  $("#filename").textContent = video.path.split(/[\\/]/).pop() || video.path;
  $("#duration").textContent = formatTime(video.duration_ms);
  $("#container").textContent = video.container || "—";
  $("#keyframes").textContent = String(video.keyframes_ms.length);
  $("#info").classList.remove("hidden");

  const streamsEl = $("#streams");
  streamsEl.innerHTML = "";
  for (const s of video.streams) {
    const chip = document.createElement("span");
    chip.className = `chip ${s.codec_type}`;
    const lang = s.language ? ` [${s.language}]` : "";
    chip.textContent = `${s.codec_type}: ${s.codec_name}${lang}`;
    streamsEl.appendChild(chip);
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
  const list = $("#segment-list");
  list.innerHTML = "";
  $("#seg-count").textContent = String(segments.length);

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
  const hint = $("#nearest-kf");
  hint.textContent = `Sin recodificar se cortaría entre keyframes: ${formatTime(beforeStart)} → ${formatTime(afterEnd)} ` +
    `(precisión exacta solo en esos puntos).`;
  hint.classList.remove("hidden");
}

function showLoading(on: boolean): void {
  const el = $("#loading");
  if (on) el.classList.remove("hidden");
  else el.classList.add("hidden");
}

function showError(msg: string): void {
  const el = $("#error");
  el.textContent = msg;
  el.classList.remove("hidden");
}
function hideError(): void {
  $("#error").classList.add("hidden");
}
function showFormError(msg: string): void {
  const el = $("#form-error");
  el.textContent = msg;
  el.classList.remove("hidden");
}
function hideFormError(): void {
  $("#form-error").classList.add("hidden");
}

function resetAfterError(): void {
  video = null;
  $("#info").classList.add("hidden");
  $("#segment-form").classList.add("hidden");
  $("#segments-section").classList.add("hidden");
}
