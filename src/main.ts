// Lógica principal del frontend (vanilla TS).
// Estado: video cargado + filas de segmentos (con estado de corte).
// Conecta el DOM con los comandos Rust (ipc.ts) y escucha eventos de progreso.

import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { analyzeVideo, cutSegments, remuxPreview, remuxRun, takeInitialFile } from "./ipc";
import type { CutDoneEvent, CutErrorEvent, RemuxPreview, SegmentRow, VideoInfo } from "./types";
import { formatTime, parseTime } from "./time";

const VIDEO_EXTS = new Set([
  "mp4", "mkv", "mov", "avi", "webm", "flv", "ts", "m2ts", "m4v", "wmv", "mpg", "mpeg", "vob", "ogv", "3gp", "mxf",
]);

// Estado de la app.
const MAX_DIVIDE_PARTS = 200;
let video: VideoInfo | null = null;
const rows: SegmentRow[] = [];

// Acción pendiente de confirmar tras el modal de preview.
let pendingAction: (() => Promise<void>) | null = null;
// ID del trabajo activo de "Remux archivo entero" (para casar cut-done/cut-error).
let convertJobId: number | null = null;
// Buffer para eventos que llegan antes de que resuelva el invoke (cortes muy rápidos).
type EarlyJobEvent =
  | { kind: "done"; payload: CutDoneEvent }
  | { kind: "error"; payload: CutErrorEvent };
const earlyEvents = new Map<number, EarlyJobEvent>();

// Los módulos ES se ejecutan tras parsear el DOM: los elementos ya existen.
const openBtn = document.getElementById("open-btn") as HTMLButtonElement | null;
const addForm = document.getElementById("add-segment");
const cutBtn = document.getElementById("cut-btn") as HTMLButtonElement | null;
const convertBtn = document.getElementById("convert-btn") as HTMLButtonElement | null;
const containerSelect = document.getElementById("container-select") as HTMLSelectElement | null;
const previewModal = document.getElementById("preview-modal");
const dropEmpty = document.getElementById("drop-empty");
openBtn?.addEventListener("click", () => void onOpen());
dropEmpty?.addEventListener("click", () => void onOpen());
dropEmpty?.addEventListener("keydown", (ev) => {
  if (ev.key === "Enter" || ev.key === " ") {
    ev.preventDefault();
    void onOpen();
  }
});
addForm?.addEventListener("submit", onAddSegment);
cutBtn?.addEventListener("click", () => void onCut());
convertBtn?.addEventListener("click", () => void onConvert());
containerSelect?.addEventListener("change", updateCutButtonLabel);

// Controles de Dividir.
const divideInput = document.getElementById("divide-input") as HTMLInputElement | null;
const divideBtn = document.getElementById("divide-btn") as HTMLButtonElement | null;
document.querySelectorAll('input[name="divide-mode"]').forEach((el) => {
  el.addEventListener("change", updateDivideInput);
});
divideInput?.addEventListener("input", updateDividePreview);
divideBtn?.addEventListener("click", onDivide);

// Modal de preview (botones, clic fuera y tecla Escape).
document.getElementById("preview-cancel")?.addEventListener("click", () => closePreviewModal());
document.getElementById("preview-confirm")?.addEventListener("click", () => {
  const action = pendingAction;
  closePreviewModal();
  if (action) void action();
});
previewModal?.addEventListener("click", (ev) => {
  if (ev.target === previewModal) closePreviewModal();
});
document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape" && previewModal && !previewModal.classList.contains("hidden")) {
    closePreviewModal();
  }
});

// Evita que el navegador/webview navegue al soltar un archivo por HTML5.
window.addEventListener("dragover", (ev) => ev.preventDefault());
window.addEventListener("drop", (ev) => ev.preventDefault());

// Drag & drop nativo de Tauri v2 (recibe rutas absolutas del sistema).
void getCurrentWebview().onDragDropEvent((event) => {
  const payload = event.payload;
  if (payload.type === "enter" || payload.type === "over") {
    setText(
      "drop-overlay-text",
      isBusy() ? "Espera a que terminen los trabajos en curso…" : "Suelta el video para abrirlo"
    );
    setHidden("drop-overlay", false);
  } else if (payload.type === "drop") {
    setHidden("drop-overlay", true);
    if (isBusy()) {
      showError("Espera a que terminen los trabajos en curso antes de abrir otro video.");
      return;
    }
    const chosen = pickDroppedVideo(payload.paths);
    if (chosen) {
      void loadVideoPath(chosen);
    }
  } else {
    setHidden("drop-overlay", true);
  }
});

// Si la app se abrió arrastrando un video sobre el .exe o con "Abrir con".
void (async () => {
  try {
    const initial = await takeInitialFile();
    if (initial) await loadVideoPath(initial);
  } catch (e) {
    showError(String(e));
  }
})();

function pickDroppedVideo(paths: string[]): string | null {
  if (!paths || paths.length === 0) return null;
  const preferred = paths.find((p) => {
    const ext = p.split(".").pop()?.toLowerCase() ?? "";
    return VIDEO_EXTS.has(ext);
  });
  return preferred ?? paths[0];
}

// Listeners de eventos del worker de Rust (se registran una vez al cargar).
void listen<CutDoneEvent>("cut-done", (ev) => {
  if (!applyCutDone(ev.payload)) {
    earlyEvents.set(ev.payload.job_id, { kind: "done", payload: ev.payload });
  }
});
void listen<CutErrorEvent>("cut-error", (ev) => {
  if (!applyCutError(ev.payload)) {
    earlyEvents.set(ev.payload.job_id, { kind: "error", payload: ev.payload });
  }
});

function applyCutDone(payload: CutDoneEvent): boolean {
  const { job_id, output, size_bytes } = payload;
  if (convertJobId !== null && job_id === convertJobId) {
    setConvertStatus(`✓ ${shortName(output)} (${formatBytes(size_bytes)})`, false);
    convertJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  const row = rows.find((r) => r.jobId === job_id);
  if (row) {
    row.status = "done";
    row.error = undefined;
    row.actualBytes = size_bytes;
    renderSegments();
    syncBusyControls();
    return true;
  }
  return false;
}

function applyCutError(payload: CutErrorEvent): boolean {
  const { job_id, error } = payload;
  if (convertJobId !== null && job_id === convertJobId) {
    setConvertStatus(`✗ ${error}`, true);
    convertJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  const row = rows.find((r) => r.jobId === job_id);
  if (row) {
    row.status = "error";
    row.error = error;
    renderSegments();
    syncBusyControls();
    return true;
  }
  return false;
}

function flushEarlyEvent(jobId: number): void {
  const ev = earlyEvents.get(jobId);
  if (!ev) return;
  earlyEvents.delete(jobId);
  if (ev.kind === "done") {
    applyCutDone(ev.payload);
  } else {
    applyCutError(ev.payload);
  }
}

function isBusy(): boolean {
  return convertJobId !== null || rows.some((r) => r.status === "running");
}

function syncBusyControls(): void {
  const busy = isBusy();
  const cutBusy = rows.some((r) => r.status === "running");
  if (openBtn) openBtn.disabled = busy;
  if (divideBtn) divideBtn.disabled = busy || !video;
  if (containerSelect) containerSelect.disabled = busy;
  if (convertBtn) {
    const c = getContainer();
    const canConvert = !!video && !!c && c !== inputExt();
    convertBtn.disabled = busy || !canConvert;
  }
  if (cutBtn && !cutBusy) {
    cutBtn.disabled = busy || rows.length === 0;
    updateCutButtonLabel();
  }
}

async function onOpen(): Promise<void> {
  if (isBusy()) return;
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
    if (!selected) return;
    await loadVideoPath(String(selected));
  } catch (e) {
    showError(String(e));
  }
}

async function loadVideoPath(path: string): Promise<void> {
  if (isBusy()) return;
  showLoading(true);
  hideError();
  try {
    video = await analyzeVideo(path);
    rows.length = 0;
    convertJobId = null;
    earlyEvents.clear();
    renderInfo();
    renderSegments();
    setHidden("drop-empty", true);
    setHidden("segment-form", false);
    setHidden("segments-section", false);
    setHidden("divide-card", false);
    // NO reseteamos el selector: recordamos la preferencia del usuario
    // (p.ej. MP4) para que el flujo MKV→MP4 sea directo al cargar.
    setConvertStatus("", false);
    updateCutButtonLabel();
    updateDivideInput();
    updateDividePreview();
    syncBusyControls();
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
  setText("size", formatBytes(video.size_bytes));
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
    showFormError("Formato de tiempo inválido. Usa SS, MM:SS.mmm o HH:MM:SS.mmm");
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

  rows.push({
    segment: { start_ms: startMs, end_ms: endMs, label },
    status: "pending",
    estimatedBytes: estimateBytes(startMs, endMs),
  });
  renderSegments();
  showNearestKeyframe(startMs, endMs);

  (document.getElementById("start") as HTMLInputElement).value = "";
  (document.getElementById("end") as HTMLInputElement).value = "";
  (document.getElementById("start") as HTMLInputElement).focus();
}

/** Estima el tamaño de salida para `-c copy`: bitrate se preserva, luego
 *  tamaño ≈ (duración_segmento / duración_total) × tamaño_input. */
function estimateBytes(startMs: number, endMs: number): number | undefined {
  if (!video || video.duration_ms === 0) return undefined;
  const segDur = endMs - startMs;
  return Math.round((segDur / video.duration_ms) * video.size_bytes);
}

/** Formatea bytes a "1.2 MB" / "850 KB" / "1.4 GB". */
function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 KB";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return i === 0 ? `${v} B` : `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

// === Dividir en partes iguales ===

type DivideMode = "count" | "size";

function divideMode(): DivideMode {
  const checked = document.querySelector('input[name="divide-mode"]:checked') as HTMLInputElement | null;
  return (checked?.value as DivideMode) ?? "count";
}

/** Ajusta el label/input según el modo (N de partes o MB de tamaño). */
function updateDivideInput(): void {
  const mode = divideMode();
  if (!divideInput) return;
  if (mode === "count") {
    setText("divide-input-label", "Nº de partes");
    divideInput.min = "2";
    divideInput.step = "1";
    if (!Number.isInteger(Number(divideInput.value)) || Number(divideInput.value) < 2) {
      divideInput.value = "2";
    }
  } else {
    setText("divide-input-label", "Tamaño máx. (MB)");
    divideInput.min = "1";
    divideInput.step = "1";
    if (Number(divideInput.value) < 1) divideInput.value = "700";
  }
  updateDividePreview();
}

/** Vista previa en vivo: cuántas partes y tamaño estimado de cada una. */
function updateDividePreview(): void {
  if (!video) {
    setText("divide-hint", "");
    return;
  }
  const n = computeDivideN();
  if (n <= 1) {
    setText("divide-hint", "El archivo ya cabe en una sola parte (no hace falta dividir).");
    return;
  }
  const maxAllowed = Math.min(MAX_DIVIDE_PARTS, Math.max(1, video.duration_ms));
  if (n > maxAllowed) {
    setText(
      "divide-hint",
      `Demasiadas partes (${n}). Máximo permitido: ${maxAllowed}.`
    );
    return;
  }
  const perPart = Math.round(video.size_bytes / n);
  setText(
    "divide-hint",
    `→ ${n} partes · ~${formatBytes(perPart)} c/u (estimado para -c copy)`
  );
}

/** Calcula N según el modo y el valor del input. */
function computeDivideN(): number {
  if (!video) return 1;
  const val = Number(divideInput?.value ?? "2");
  if (!Number.isFinite(val) || val <= 0) return 1;
  if (divideMode() === "count") {
    return Math.max(1, Math.floor(val));
  }
  // Modo tamaño: N = ceil(tamaño_total / tamaño_objetivo_bytes).
  const targetBytes = val * 1024 * 1024;
  if (targetBytes <= 0) return 1;
  return Math.max(1, Math.ceil(video.size_bytes / targetBytes));
}

/** Al pulsar "Dividir": reemplaza los segmentos actuales por N partes iguales. */
function onDivide(): void {
  if (!video || isBusy()) return;
  hideError();
  const n = computeDivideN();
  if (n <= 1) {
    showError("No hace falta dividir: el archivo ya cabe en una sola parte.");
    return;
  }
  const maxAllowed = Math.min(MAX_DIVIDE_PARTS, Math.max(1, video.duration_ms));
  if (n > maxAllowed) {
    showError(`Demasiadas partes (${n}). El máximo permitido para este video es ${maxAllowed}.`);
    return;
  }
  rows.length = 0;
  splitIntoN(n);
  renderSegments();
}

/** Genera N segmentos iguales y los añade a `rows` con etiquetas "parte 1..N". */
function splitIntoN(n: number): void {
  if (!video) return;
  const total = video.duration_ms;
  const part = total / n;
  for (let i = 0; i < n; i++) {
    const startMs = Math.round(part * i);
    const endMs = i === n - 1 ? total : Math.round(part * (i + 1));
    if (endMs <= startMs) continue;
    rows.push({
      segment: { start_ms: startMs, end_ms: endMs, label: `parte ${i + 1}` },
      status: "pending",
      estimatedBytes: estimateBytes(startMs, endMs),
    });
  }
}

/** Contenedor seleccionado (null = "Mismo"). */
function getContainer(): string | null {
  const v = containerSelect?.value ?? "";
  return v ? v : null;
}

/** Actualiza la etiqueta del botón Cortar, el botón Remux y el hint según el contenedor
 *  seleccionado. Así queda evidente qué operación realizará cada botón. */
function updateCutButtonLabel(): void {
  const c = getContainer();
  if (cutBtn && cutBtn.textContent !== "Cortando…") {
    cutBtn.textContent = c ? `Cortar → ${c.toUpperCase()}` : "Cortar";
  }
  if (convertBtn) {
    const different = !!c && c !== inputExt();
    convertBtn.textContent = different
      ? `Remux archivo entero → ${c.toUpperCase()}`
      : "Remux archivo entero";
    convertBtn.disabled = isBusy() || !video || !different;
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
  if (!video || rows.length === 0 || isBusy()) return;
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
          "Cortar segmentos con conversión de contenedor",
          `${rows.length} segmento(s) en ${container.toUpperCase()}`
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
  if (!video || rows.length === 0 || isBusy()) return;
  for (const r of rows) {
    r.status = "running";
    r.error = undefined;
    r.jobId = undefined;
    r.actualBytes = undefined;
  }
  if (cutBtn) {
    cutBtn.disabled = true;
    cutBtn.textContent = "Cortando…";
  }
  syncBusyControls();
  renderSegments();
  try {
    const queued = await cutSegments(
      video.path,
      rows.map((r) => r.segment),
      container
    );
    queued.forEach((q, i) => {
      if (rows[i]) {
        rows[i].jobId = q.job_id;
        rows[i].output = q.output;
      }
    });
    renderSegments();
    // Aplica cualquier evento cut-done/cut-error que haya llegado antes de resolver el invoke.
    queued.forEach((q) => flushEarlyEvent(q.job_id));
  } catch (e) {
    for (const r of rows) {
      if (r.status === "running") r.status = "pending";
    }
    showError(String(e));
    renderSegments();
    if (cutBtn) {
      cutBtn.textContent = "Cortar";
    }
    syncBusyControls();
  }
}

async function onConvert(): Promise<void> {
  if (!video || isBusy()) return;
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
  if (!video || isBusy()) return;
  if (convertBtn) convertBtn.disabled = true;
  setConvertStatus("Convirtiendo…", false);
  try {
    const queued = await remuxRun(video.path, container);
    convertJobId = queued.job_id;
    renderSegments();
    syncBusyControls();
    flushEarlyEvent(queued.job_id);
  } catch (e) {
    setConvertStatus(`✗ ${String(e)}`, true);
    convertJobId = null;
    renderSegments();
    syncBusyControls();
  }
}

// --- Modal de preview --------------------------------------------------------

function showPreviewModal(
  preview: RemuxPreview,
  onConfirm: () => Promise<void>,
  title: string,
  outputSummary?: string
): void {
  pendingAction = onConfirm;
  setText("preview-title", title);
  setText("preview-output", `Salida: ${outputSummary ?? preview.output_path}`);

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

function renderSegments(): void {
  const list = document.getElementById("segment-list");
  if (!list) return;
  list.innerHTML = "";
  setText("seg-count", String(rows.length));

  const busy = isBusy();
  const cutBusy = rows.some((r) => r.status === "running");
  if (cutBtn && !cutBusy) {
    cutBtn.disabled = busy || rows.length === 0;
    cutBtn.textContent = "Cortar";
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
    status.textContent = statusText(row);
    if (row.status === "error" && row.error) {
      status.title = row.error;
    }

    const del = document.createElement("button");
    del.className = "del secondary";
    del.type = "button";
    del.textContent = "Quitar";
    del.disabled = busy;
    del.addEventListener("click", () => {
      if (isBusy()) return;
      rows.splice(i, 1);
      renderSegments();
    });

    li.append(times, dur, lbl, status, del);
    list.appendChild(li);
  });
}

function statusText(row: SegmentRow): string {
  const sizeStr = (bytes?: number) => (bytes ? `(${formatBytes(bytes)})` : "");
  switch (row.status) {
    case "pending":
      return row.estimatedBytes ? `~ ${formatBytes(row.estimatedBytes)}` : "…";
    case "running":
      return "cortando";
    case "done": {
      const out = row.output ? shortName(row.output) : "✓";
      return `✓ ${out} ${sizeStr(row.actualBytes)}`.trim();
    }
    case "error":
      return row.error ? `✗ ${row.error.slice(0, 30)}` : "✗ error";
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
  setHidden("drop-empty", false);
  setHidden("info", true);
  setHidden("segment-form", true);
  setHidden("segments-section", true);
  setHidden("divide-card", true);
}
