// Lógica principal del frontend (vanilla TS).
// Estado: video cargado + filas de segmentos (con estado de corte).
// Conecta el DOM con los comandos Rust (ipc.ts) y escucha eventos de progreso.

import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { analyzeVideo, cutSegments, remuxPreview, remuxRun } from "./ipc";
import type { CutErrorEvent, RemuxPreview, SegmentRow, VideoInfo } from "./types";
import { formatTime, parseTime } from "./time";

// Estado de la app.
let video: VideoInfo | null = null;
const rows: SegmentRow[] = [];

// Acción pendiente de confirmar tras el modal de preview.
let pendingAction: (() => Promise<void>) | null = null;
// Ruta de salida del "Convertir todo" (para casar el evento cut-done).
let convertOutput: string | null = null;

// Los módulos ES se ejecutan tras parsear el DOM: los elementos ya existen.
const openBtn = document.getElementById("open-btn");
const addForm = document.getElementById("add-segment");
const cutBtn = document.getElementById("cut-btn") as HTMLButtonElement | null;
const convertBtn = document.getElementById("convert-btn") as HTMLButtonElement | null;
const containerSelect = document.getElementById("container-select") as HTMLSelectElement | null;
openBtn?.addEventListener("click", () => void onOpen());
addForm?.addEventListener("submit", onAddSegment);
cutBtn?.addEventListener("click", () => void onCut());
convertBtn?.addEventListener("click", () => void onConvert());
containerSelect?.addEventListener("change", updateCutButtonLabel);

// Modal de preview.
document.getElementById("preview-cancel")?.addEventListener("click", () => closePreviewModal());
document.getElementById("preview-confirm")?.addEventListener("click", () => {
  const action = pendingAction;
  closePreviewModal();
  if (action) void action();
});

// Listeners de eventos del worker de Rust (se registran una vez al cargar).
void listen<string>("cut-done", (ev) => {
  if (ev.payload === convertOutput && convertOutput) {
    setConvertStatus(`✓ ${shortName(convertOutput)}`, false);
    convertOutput = null;
    if (convertBtn) convertBtn.disabled = false;
    return;
  }
  const row = rows.find((r) => r.output === ev.payload);
  if (row) {
    row.status = "done";
    row.error = undefined;
    renderSegments();
  }
  maybeReenableCut();
});
void listen<CutErrorEvent>("cut-error", (ev) => {
  if (ev.payload.output === convertOutput && convertOutput) {
    setConvertStatus(`✗ ${ev.payload.error}`, true);
    convertOutput = null;
    if (convertBtn) convertBtn.disabled = false;
    return;
  }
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
    rows.length = 0;
    convertOutput = null;
    renderInfo();
    renderSegments();
    setHidden("segment-form", false);
    setHidden("segments-section", false);
    // NO reseteamos el selector: recordamos la preferencia del usuario
    // (p.ej. MP4) para que el flujo MKV→MP4 sea directo al cargar.
    setConvertStatus("", false);
    if (convertBtn) convertBtn.disabled = false;
    updateCutButtonLabel();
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

/** Contenedor seleccionado (null = "Mismo"). */
function getContainer(): string | null {
  const v = containerSelect?.value ?? "";
  return v ? v : null;
}

/** Actualiza la etiqueta del botón Cortar y el hint según el contenedor
 *  seleccionado. Así queda evidente que el selector afecta al corte. */
function updateCutButtonLabel(): void {
  const c = getContainer();
  if (cutBtn && !cutBtn.disabled) {
    cutBtn.textContent = c ? `Cortar → ${c.toUpperCase()}` : "Cortar";
  } else if (cutBtn && cutBtn.disabled && cutBtn.textContent !== "Cortando…") {
    cutBtn.textContent = c ? `Cortar → ${c.toUpperCase()}` : "Cortar";
  }
  setText(
    "container-hint",
    c ? `segmentos en ${c.toUpperCase()}` : "mismo que el original"
  );
}

/** Extensión del input (sin punto). */
function inputExt(): string {
  if (!video) return "";
  const parts = video.path.split(".");
  return parts.length > 1 ? (parts.pop() || "").toLowerCase() : "";
}

async function onCut(): Promise<void> {
  if (!video || rows.length === 0) return;
  hideError();
  const container = getContainer();

  // Si cambia el contenedor y hay streams incompatibles, mostramos preview.
  if (container && container !== inputExt()) {
    try {
      const preview = await remuxPreview(video.path, container);
      if (!preview.all_copy) {
        showPreviewModal(
          preview,
          () => doCut(container),
          "Cortar segmentos con conversión de contenedor"
        );
        return;
      }
    } catch (e) {
      showError(String(e));
      return;
    }
  }
  await doCut(container);
}

async function doCut(container: string | null): Promise<void> {
  if (!video || rows.length === 0) return;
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
      rows.map((r) => r.segment),
      container
    );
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
      updateCutButtonLabel();
    }
  }
}

async function onConvert(): Promise<void> {
  if (!video) return;
  hideError();
  const container = getContainer();
  if (!container) {
    showError("Elige un contenedor de salida distinto a 'Mismo'.");
    return;
  }
  if (container === inputExt()) {
    showError(`El contenedor elegido (${container}) coincide con el original.`);
    return;
  }
  try {
    const preview = await remuxPreview(video.path, container);
    showPreviewModal(preview, () => doConvert(container), "Convertir contenedor");
  } catch (e) {
    showError(String(e));
  }
}

async function doConvert(container: string): Promise<void> {
  if (!video) return;
  if (convertBtn) convertBtn.disabled = true;
  setConvertStatus("Convirtiendo…", false);
  try {
    convertOutput = await remuxRun(video.path, container);
  } catch (e) {
    setConvertStatus(`✗ ${String(e)}`, true);
    if (convertBtn) convertBtn.disabled = false;
    convertOutput = null;
  }
}

// --- Modal de preview --------------------------------------------------------

function showPreviewModal(
  preview: RemuxPreview,
  onConfirm: () => Promise<void>,
  _title: string
): void {
  pendingAction = onConfirm;
  setText("preview-output", `Salida: ${preview.output_path}`);

  const warn = document.getElementById("preview-warning");
  if (warn) {
    if (preview.needs_video_reencode) {
      warn.textContent = "⚠ El video se recodificará (lento). Los streams de audio/subs compatibles se copian.";
      warn.classList.remove("hidden");
    } else if (!preview.all_copy) {
      warn.textContent = "Algunos streams se transcodificarán (audio/subs, rápido).";
      warn.classList.remove("hidden");
    } else {
      warn.classList.add("hidden");
    }
  }

  const list = document.getElementById("preview-streams");
  if (list) {
    list.innerHTML = "";
    for (const s of preview.streams) {
      const li = document.createElement("li");
      const head = document.createElement("span");
      head.textContent = `${s.codec_type}/${s.codec_name}`;
      const act = document.createElement("span");
      act.className = `act ${actionClass(s.action)}`;
      act.textContent = `→ ${s.action}`;
      li.append(head, act);
      list.appendChild(li);
    }
  }
  document.getElementById("preview-modal")?.classList.remove("hidden");
}

function closePreviewModal(): void {
  document.getElementById("preview-modal")?.classList.add("hidden");
  pendingAction = null;
}

function actionClass(action: string): string {
  if (action === "copy") return "copy";
  if (action === "drop") return "drop";
  if (action.startsWith("transcode")) return "transcode";
  return "";
}

// --- Estado de segmentos -----------------------------------------------------

function maybeReenableCut(): void {
  const busy = rows.some((r) => r.status === "pending" || r.status === "running");
  if (!busy && cutBtn) {
    cutBtn.disabled = rows.length === 0;
    updateCutButtonLabel();
  }
}

function renderSegments(): void {
  const list = document.getElementById("segment-list");
  if (!list) return;
  list.innerHTML = "";
  setText("seg-count", String(rows.length));

  const busy = rows.some((r) => r.status === "running");
  if (cutBtn && !busy) {
    cutBtn.disabled = rows.length === 0;
    updateCutButtonLabel();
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

function setConvertStatus(msg: string, isError: boolean): void {
  const el = document.getElementById("convert-status");
  if (!el) return;
  el.textContent = msg;
  el.classList.toggle("hidden", !msg);
  el.classList.toggle("error", isError && msg.startsWith("✗"));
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
