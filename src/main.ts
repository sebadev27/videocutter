// Lógica principal del frontend (vanilla TS).
// Estado: video cargado + filas de segmentos (con estado de corte).
// Conecta el DOM con los comandos Rust (ipc.ts) y escucha eventos de progreso.

import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { analyzeVideo, cutSegments } from "./ipc";
import type { CutErrorEvent, SegmentRow, VideoInfo } from "./types";
import { formatTime, parseTime } from "./time";

// Estado de la app.
let video: VideoInfo | null = null;
const rows: SegmentRow[] = [];

// Los módulos ES se ejecutan tras parsear el DOM: los elementos ya existen.
const openBtn = document.getElementById("open-btn");
const addForm = document.getElementById("add-segment");
const cutBtn = document.getElementById("cut-btn") as HTMLButtonElement | null;
openBtn?.addEventListener("click", () => void onOpen());
addForm?.addEventListener("submit", onAddSegment);
cutBtn?.addEventListener("click", () => void onCut());

// Listeners de eventos del worker de Rust (se registran una vez al cargar).
void listen<string>("cut-done", (ev) => {
  const row = rows.find((r) => r.output === ev.payload);
  if (row) {
    row.status = "done";
    row.error = undefined;
    renderSegments();
  }
  maybeReenableCut();
});
void listen<CutErrorEvent>("cut-error", (ev) => {
  const row = rows.find((r) => r.output === ev.payload.output);
  if (row) {
    row.status = "error";
    row.error = ev.payload.error;
    renderSegments();
  }
  maybeReenableCut();
});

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
    // Reinicia la lista de segmentos al cargar un video nuevo.
    rows.length = 0;
    renderInfo();
    renderSegments();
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

  rows.push({ segment: { start_ms: startMs, end_ms: endMs, label }, status: "pending" });
  renderSegments();
  showNearestKeyframe(startMs, endMs);

  (document.getElementById("start") as HTMLInputElement).value = "";
  (document.getElementById("end") as HTMLInputElement).value = "";
  (document.getElementById("start") as HTMLInputElement).focus();
}

async function onCut(): Promise<void> {
  if (!video || rows.length === 0) return;
  hideError();

  // Resetea estados previos y deshabilita el botón.
  for (const r of rows) {
    r.status = "pending";
    r.error = undefined;
  }
  if (cutBtn) {
    cutBtn.disabled = true;
    cutBtn.textContent = "Cortando…";
  }
  renderSegments();

  try {
    const outputs = await cutSegments(
      video.path,
      rows.map((r) => r.segment)
    );
    // Asocia cada salida a su fila y marca "running" hasta que llegue el evento.
    outputs.forEach((o, i) => {
      if (rows[i]) {
        rows[i].output = o;
        rows[i].status = "running";
      }
    });
    renderSegments();
  } catch (e) {
    showError(String(e));
    if (cutBtn) {
      cutBtn.disabled = false;
      cutBtn.textContent = "Cortar (sin recodificar)";
    }
  }
}

function maybeReenableCut(): void {
  // Si ninguna fila está pendiente o corriendo, el trabajo terminó.
  const busy = rows.some((r) => r.status === "pending" || r.status === "running");
  if (!busy && cutBtn) {
    cutBtn.disabled = false;
    cutBtn.textContent = "Cortar (sin recodificar)";
  }
}

function renderSegments(): void {
  const list = document.getElementById("segment-list");
  if (!list) return;
  list.innerHTML = "";
  setText("seg-count", String(rows.length));

  // Botón Cortar habilitado solo si hay filas y ninguna en proceso.
  const busy = rows.some((r) => r.status === "running");
  if (cutBtn && !busy) {
    cutBtn.disabled = rows.length === 0;
  }

  rows.forEach((row, i) => {
    const seg = row.segment;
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

    const status = document.createElement("span");
    status.className = `status status-${row.status}`;
    status.textContent = statusText(row.status, row.output, row.error);
    if (row.status === "error" && row.error) {
      status.title = row.error;
    }

    const del = document.createElement("button");
    del.className = "del secondary";
    del.type = "button";
    del.textContent = "Quitar";
    del.addEventListener("click", () => {
      rows.splice(i, 1);
      renderSegments();
    });

    li.append(times, dur, lbl, status, del);
    list.appendChild(li);
  });
}

function statusText(status: SegmentRow["status"], output?: string, error?: string): string {
  switch (status) {
    case "pending":
      return "…";
    case "running":
      return "cortando";
    case "done":
      return output ? `✓ ${shortName(output)}` : "✓";
    case "error":
      return error ? `✗ ${error.slice(0, 30)}` : "✗ error";
  }
}

function shortName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

function showNearestKeyframe(startMs: number, endMs: number): void {
  if (!video || video.keyframes_ms.length === 0) return;
  const beforeStart = video.keyframes_ms.filter((k) => k <= startMs).pop() ?? 0;
  const afterEnd =
    video.keyframes_ms.find((k) => k >= endMs) ??
    video.keyframes_ms[video.keyframes_ms.length - 1];
  const hint = document.getElementById("nearest-kf");
  if (!hint) return;
  hint.textContent =
    `Sin recodificar se cortaría entre keyframes: ${formatTime(beforeStart)} → ${formatTime(afterEnd)} ` +
    `(precisión exacta solo en esos puntos).`;
  hint.classList.remove("hidden");
}

// Helpers null-safe: si faltara un elemento (cache stale del webview), no rompen.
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
