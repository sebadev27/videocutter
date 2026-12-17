// Lógica principal del frontend (vanilla TS).
// Estado: video cargado + filas de segmentos (con estado de corte).
// Conecta el DOM con los comandos Rust (ipc.ts) y escucha eventos de progreso.

import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import {
  analyzeVideo,
  cancelJobs,
  cutSegments,
  loadKeyframes,
  mergeSegments,
  remuxPreview,
  remuxRun,
  takeInitialFile,
} from "./ipc";
import type {
  CutCancelledEvent,
  CutDoneEvent,
  CutErrorEvent,
  CutProgressEvent,
  RemuxPreview,
  SegmentRow,
  VideoInfo,
} from "./types";
import {
  MAX_DIVIDE_PARTS,
  type DivideMode,
  computePartCount,
  estimateSegmentBytes,
  findNearestKeyframes,
  formatBytes,
  splitDurationIntoSegments,
} from "./divide";
import { formatTime, parseTime } from "./time";
import { createHybridViewer } from "./viewer";

const VIDEO_EXTS = new Set([
  "mp4", "mkv", "mov", "avi", "webm", "flv", "ts", "m2ts", "m4v", "wmv", "mpg", "mpeg", "vob", "ogv", "3gp", "mxf",
]);

// Estado de la app.
let video: VideoInfo | null = null;
const rows: SegmentRow[] = [];

// Acción pendiente de confirmar tras el modal de preview.
let pendingAction: (() => Promise<void>) | null = null;
// ID del trabajo activo de "Remux archivo entero" y ruta resultante para "Abrir carpeta".
let convertJobId: number | null = null;
let lastConvertOutput: string | null = null;
// ID del trabajo activo de "Unir en 1 video" y ruta resultante.
let mergeJobId: number | null = null;
let lastMergeOutput: string | null = null;
// Carpeta de salida personalizada (null = misma carpeta que el video original).
let outputDir: string | null = null;
// Sugerencia de ajuste exacto a keyframes para el último segmento añadido.
let pendingKeyframeSnap: { row: SegmentRow; beforeStart: number; afterEnd: number } | null = null;
// Contador de generación de video cargado para descartar keyframes de cargas previas.
let loadGeneration = 0;
let dragOverlayVisible = false;
// Buffer para eventos que llegan antes de que resuelva el invoke (cortes muy rápidos).
type EarlyJobEvent =
  | { kind: "done"; payload: CutDoneEvent }
  | { kind: "error"; payload: CutErrorEvent }
  | { kind: "cancelled"; payload: CutCancelledEvent };
const earlyEvents = new Map<number, EarlyJobEvent>();

// Los módulos ES se ejecutan tras parsear el DOM: los elementos ya existen.
const openBtn = document.getElementById("open-btn") as HTMLButtonElement | null;
const addForm = document.getElementById("add-segment");
const cutBtn = document.getElementById("cut-btn") as HTMLButtonElement | null;
const cancelCutBtn = document.getElementById("cancel-cut-btn") as HTMLButtonElement | null;
const mergeCheckbox = document.getElementById("merge-checkbox") as HTMLInputElement | null;
const mergeRevealBtn = document.getElementById("merge-reveal-btn") as HTMLButtonElement | null;
const convertBtn = document.getElementById("convert-btn") as HTMLButtonElement | null;
const cancelConvertBtn = document.getElementById("cancel-convert-btn") as HTMLButtonElement | null;
const convertRevealBtn = document.getElementById("convert-reveal-btn") as HTMLButtonElement | null;
const outdirBtn = document.getElementById("outdir-btn") as HTMLButtonElement | null;
const outdirResetBtn = document.getElementById("outdir-reset-btn") as HTMLButtonElement | null;
const snapKfBtn = document.getElementById("snap-kf-btn") as HTMLButtonElement | null;
const containerSelect = document.getElementById("container-select") as HTMLSelectElement | null;
const previewModal = document.getElementById("preview-modal");
const dropEmpty = document.getElementById("drop-empty");

// Visor híbrido desplegable (colapsado por defecto: 0 carga hasta que el usuario lo abre).
const viewer = createHybridViewer({
  onMarkStart(ms) {
    setSegmentInput("start", ms);
  },
  onMarkEnd(ms) {
    setSegmentInput("end", ms);
  },
  isModalOpen() {
    return !!previewModal && !previewModal.classList.contains("hidden");
  },
});

function setSegmentInput(id: "start" | "end", ms: number): void {
  const input = document.getElementById(id) as HTMLInputElement | null;
  if (!input) return;
  input.value = formatTime(ms);
  input.classList.remove("input-flash");
  // Fuerza reflow para reiniciar el destello visual sutil al marcar repetidamente.
  void input.offsetWidth;
  input.classList.add("input-flash");
  window.setTimeout(() => input.classList.remove("input-flash"), 360);
  hideFormError();
}
openBtn?.addEventListener("click", () => void onOpen());
convertRevealBtn?.addEventListener("click", () => {
  if (lastConvertOutput) void revealOutput(lastConvertOutput);
});
mergeRevealBtn?.addEventListener("click", () => {
  if (lastMergeOutput) void revealOutput(lastMergeOutput);
});
cancelCutBtn?.addEventListener("click", () => void onCancelJobs());
cancelConvertBtn?.addEventListener("click", () => void onCancelJobs());
outdirBtn?.addEventListener("click", () => void onChooseOutputDir());
outdirResetBtn?.addEventListener("click", onResetOutputDir);
snapKfBtn?.addEventListener("click", onSnapToKeyframes);
mergeCheckbox?.addEventListener("change", updateCutButtonLabel);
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
    if (!dragOverlayVisible) {
      dragOverlayVisible = true;
      setText(
        "drop-overlay-text",
        isBusy() ? "Espera a que terminen los trabajos en curso…" : "Suelta el video para abrirlo"
      );
      setHidden("drop-overlay", false);
    }
  } else if (payload.type === "drop") {
    dragOverlayVisible = false;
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
    if (dragOverlayVisible) {
      dragOverlayVisible = false;
      setHidden("drop-overlay", true);
    }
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
void listen<CutProgressEvent>("cut-progress", (ev) => {
  applyCutProgress(ev.payload);
});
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
void listen<CutCancelledEvent>("cut-cancelled", (ev) => {
  if (!applyCutCancelled(ev.payload)) {
    earlyEvents.set(ev.payload.job_id, { kind: "cancelled", payload: ev.payload });
  }
});

function applyCutProgress(payload: CutProgressEvent): void {
  const { job_id, percent, speed } = payload;
  const pct = Math.max(0, Math.min(100, Math.round(percent)));
  const speedText = speed > 0 ? ` · ${speed.toFixed(1)}x` : "";

  if (convertJobId !== null && job_id === convertJobId) {
    setConvertStatus(`Convirtiendo… ${pct}%${speedText}`, false);
    setConvertProgress(pct);
    return;
  }

  if (mergeJobId !== null && job_id === mergeJobId) {
    setMergeStatus(`Uniendo… ${pct}%${speedText}`, false);
    setMergeProgress(pct);
    return;
  }

  const row = rows.find((r) => r.jobId === job_id);
  if (row && row.status === "running") {
    row.progressPct = pct;
    row.speed = speed;
    const li = document.querySelector(`li[data-job-id="${job_id}"]`);
    if (li) {
      const statusEl = li.querySelector(".status");
      if (statusEl) statusEl.textContent = statusText(row);
      const fill = li.querySelector(".progress-fill") as HTMLElement | null;
      if (fill) fill.style.width = `${pct}%`;
    }
  }
}

function applyCutDone(payload: CutDoneEvent): boolean {
  const { job_id, output, size_bytes } = payload;
  if (convertJobId !== null && job_id === convertJobId) {
    setConvertStatus(`✓ ${shortName(output)} (${formatBytes(size_bytes)})`, false);
    setConvertProgress(null);
    lastConvertOutput = output;
    setHidden("convert-reveal-btn", false);
    convertJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  if (mergeJobId !== null && job_id === mergeJobId) {
    setMergeStatus(`✓ ${shortName(output)} (${formatBytes(size_bytes)})`, false);
    setMergeProgress(null);
    lastMergeOutput = output;
    setHidden("merge-reveal-btn", false);
    mergeJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  const row = rows.find((r) => r.jobId === job_id);
  if (row) {
    row.status = "done";
    row.error = undefined;
    row.progressPct = 100;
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
    setConvertProgress(null);
    lastConvertOutput = null;
    setHidden("convert-reveal-btn", true);
    convertJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  if (mergeJobId !== null && job_id === mergeJobId) {
    setMergeStatus(`✗ ${error}`, true);
    setMergeProgress(null);
    lastMergeOutput = null;
    setHidden("merge-reveal-btn", true);
    mergeJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  const row = rows.find((r) => r.jobId === job_id);
  if (row) {
    row.status = "error";
    row.error = error;
    row.progressPct = undefined;
    renderSegments();
    syncBusyControls();
    return true;
  }
  return false;
}

function applyCutCancelled(payload: CutCancelledEvent): boolean {
  const { job_id } = payload;
  if (convertJobId !== null && job_id === convertJobId) {
    setConvertStatus("Cancelado", false);
    setConvertProgress(null);
    lastConvertOutput = null;
    setHidden("convert-reveal-btn", true);
    convertJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  if (mergeJobId !== null && job_id === mergeJobId) {
    setMergeStatus("Cancelado", false);
    setMergeProgress(null);
    lastMergeOutput = null;
    setHidden("merge-reveal-btn", true);
    mergeJobId = null;
    renderSegments();
    syncBusyControls();
    return true;
  }
  const row = rows.find((r) => r.jobId === job_id);
  if (row) {
    row.status = "cancelled";
    row.error = undefined;
    row.progressPct = undefined;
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
  } else if (ev.kind === "error") {
    applyCutError(ev.payload);
  } else {
    applyCutCancelled(ev.payload);
  }
}

function isBusy(): boolean {
  return convertJobId !== null || mergeJobId !== null || rows.some((r) => r.status === "running");
}

function syncBusyControls(): void {
  const busy = isBusy();
  const cutOrMergeBusy = mergeJobId !== null || rows.some((r) => r.status === "running");
  if (openBtn) openBtn.disabled = busy;
  if (divideBtn) divideBtn.disabled = busy || !video;
  if (containerSelect) containerSelect.disabled = busy;
  if (mergeCheckbox) mergeCheckbox.disabled = busy;
  if (outdirBtn) outdirBtn.disabled = busy;
  if (outdirResetBtn) outdirResetBtn.disabled = busy;
  if (snapKfBtn) snapKfBtn.disabled = busy;

  setHidden("cancel-cut-btn", !cutOrMergeBusy);
  setHidden("cancel-convert-btn", convertJobId === null);

  if (convertBtn) {
    const c = getContainer();
    const canConvert = !!video && !!c && c !== inputExt();
    convertBtn.disabled = busy || !canConvert;
  }
  if (cutBtn && !cutOrMergeBusy) {
    cutBtn.disabled = busy || rows.length === 0;
    updateCutButtonLabel();
  }
}

async function onCancelJobs(): Promise<void> {
  try {
    await cancelJobs();
  } catch (e) {
    showError(`No se pudo cancelar: ${String(e)}`);
  }
}

async function onChooseOutputDir(): Promise<void> {
  if (isBusy()) return;
  try {
    const selected = await open({ directory: true, multiple: false });
    if (!selected) return;
    outputDir = String(selected);
    renderOutputDir();
  } catch (e) {
    showError(String(e));
  }
}

function onResetOutputDir(): void {
  if (isBusy()) return;
  outputDir = null;
  renderOutputDir();
}

function renderOutputDir(): void {
  const el = document.getElementById("outdir-text");
  if (el) {
    el.textContent = outputDir ?? "misma carpeta que el original";
    el.title = outputDir ?? "";
  }
  setHidden("outdir-reset-btn", !outputDir);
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
  const gen = ++loadGeneration;
  showLoading(true);
  hideError();
  setHidden("nearest-kf-row", true);
  pendingKeyframeSnap = null;
  try {
    const info = await analyzeVideo(path);
    if (gen !== loadGeneration) return;
    video = info;
    rows.length = 0;
    convertJobId = null;
    lastConvertOutput = null;
    mergeJobId = null;
    lastMergeOutput = null;
    earlyEvents.clear();
    const hasVideoStream = video.streams.some((s) => s.codec_type === "video" && !s.attached_pic);
    renderInfo(hasVideoStream);
    renderSegments();
    renderOutputDir();
    setHidden("drop-empty", true);
    setHidden("segment-form", false);
    setHidden("segments-section", false);
    setHidden("divide-card", false);
    // NO reseteamos el selector ni la carpeta destino: recordamos la preferencia del usuario.
    setConvertStatus("", false);
    setConvertProgress(null);
    setHidden("convert-reveal-btn", true);
    setMergeStatus("", false);
    setMergeProgress(null);
    setHidden("merge-reveal-btn", true);
    setHidden("merge-status-row", true);
    updateCutButtonLabel();
    updateDivideInput();
    updateDividePreview();
    syncBusyControls();
    viewer.setVideo(video);

    // Escanea keyframes en segundo plano sin bloquear la UI.
    if (hasVideoStream) {
      void fetchKeyframesInBackground(path, gen);
    }
  } catch (e) {
    if (gen === loadGeneration) {
      showError(String(e));
      resetAfterError();
    }
  } finally {
    if (gen === loadGeneration) {
      showLoading(false);
    }
  }
}

async function fetchKeyframesInBackground(path: string, gen: number): Promise<void> {
  try {
    const kfs = await loadKeyframes(path);
    if (gen !== loadGeneration || !video) return;
    video.keyframes_ms = kfs;
    setText("keyframes", String(kfs.length));
    viewer.updateKeyframes(kfs);
    const last = rows[rows.length - 1];
    if (last) {
      showNearestKeyframe(last);
    }
  } catch {
    if (gen === loadGeneration) {
      setText("keyframes", "—");
    }
  }
}

function renderInfo(loadingKeyframes = false): void {
  if (!video) return;
  setText("filename", video.path.split(/[\\/]/).pop() || video.path);
  setText("duration", formatTime(video.duration_ms));
  setText("container", video.container || "—");
  setText(
    "keyframes",
    loadingKeyframes ? "calculando…" : String(video.keyframes_ms.length)
  );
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

  const newRow: SegmentRow = {
    segment: { start_ms: startMs, end_ms: endMs, label },
    status: "pending",
    estimatedBytes: estimateBytes(startMs, endMs),
  };
  rows.push(newRow);
  renderSegments();
  showNearestKeyframe(newRow);

  (document.getElementById("start") as HTMLInputElement).value = "";
  (document.getElementById("end") as HTMLInputElement).value = "";
  (document.getElementById("start") as HTMLInputElement).focus();
}

function estimateBytes(startMs: number, endMs: number): number | undefined {
  if (!video) return undefined;
  return estimateSegmentBytes(startMs, endMs, video.duration_ms, video.size_bytes);
}

// === Dividir en partes iguales ===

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
  return computePartCount(divideMode(), val, video.size_bytes);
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
  for (const segment of splitDurationIntoSegments(video.duration_ms, n)) {
    rows.push({
      segment,
      status: "pending",
      estimatedBytes: estimateBytes(segment.start_ms, segment.end_ms),
    });
  }
}

/** Contenedor seleccionado (null = "Mismo"). */
function getContainer(): string | null {
  const v = containerSelect?.value ?? "";
  return v ? v : null;
}

/** Actualiza la etiqueta del botón Cortar/Unir, el botón Remux y el hint según el contenedor
 *  y el modo seleccionado. */
function updateCutButtonLabel(): void {
  const c = getContainer();
  const isMerge = !!mergeCheckbox?.checked;
  const actionVerb = isMerge ? "Unir" : "Cortar";
  const busyText = cutBtn?.textContent;
  if (cutBtn && busyText !== "Cortando…" && busyText !== "Uniendo…") {
    cutBtn.textContent = c ? `${actionVerb} → ${c.toUpperCase()}` : actionVerb;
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
    c
      ? `${isMerge ? "video unido" : "segmentos"} en ${c.toUpperCase()}`
      : "mismo que el original"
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
  const isMerge = !!mergeCheckbox?.checked;

  // Si cambia el contenedor y hay streams incompatibles, mostramos preview.
  if (container && container !== inputExt()) {
    try {
      const preview = await remuxPreview(video.path, container, outputDir);
      if (!preview.all_copy) {
        showPreviewModal(
          preview,
          () => (isMerge ? doMerge(container) : doCut(container)),
          isMerge
            ? "Unir segmentos con conversión de contenedor"
            : "Cortar segmentos con conversión de contenedor",
          isMerge
            ? `1 video unido (${rows.length} segmentos) en ${container.toUpperCase()}`
            : `${rows.length} segmento(s) en ${container.toUpperCase()}`
        );
        return;
      }
    } catch (e) {
      showError(String(e));
      return;
    }
  }
  if (isMerge) {
    await doMerge(container);
  } else {
    await doCut(container);
  }
}

async function doCut(container: string | null): Promise<void> {
  if (!video || rows.length === 0 || isBusy()) return;
  setHidden("merge-status-row", true);
  for (const r of rows) {
    r.status = "running";
    r.error = undefined;
    r.jobId = undefined;
    r.progressPct = 0;
    r.speed = undefined;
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
      container,
      outputDir
    );
    queued.forEach((q, i) => {
      if (rows[i]) {
        rows[i].jobId = q.job_id;
        rows[i].output = q.output;
      }
    });
    renderSegments();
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

async function doMerge(container: string | null): Promise<void> {
  if (!video || rows.length === 0 || isBusy()) return;
  lastMergeOutput = null;
  setHidden("merge-reveal-btn", true);
  setHidden("merge-status-row", false);
  setMergeProgress(0);
  setMergeStatus("Uniendo… 0%", false);
  if (cutBtn) {
    cutBtn.disabled = true;
    cutBtn.textContent = "Uniendo…";
  }
  try {
    const queued = await mergeSegments(
      video.path,
      rows.map((r) => r.segment),
      container,
      outputDir
    );
    mergeJobId = queued.job_id;
    renderSegments();
    syncBusyControls();
    flushEarlyEvent(queued.job_id);
  } catch (e) {
    setMergeStatus(`✗ ${String(e)}`, true);
    setMergeProgress(null);
    mergeJobId = null;
    if (cutBtn) cutBtn.textContent = "Unir";
    renderSegments();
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
    const preview = await remuxPreview(video.path, container, outputDir);
    showPreviewModal(preview, () => doConvert(container), "Convertir contenedor");
  } catch (e) {
    showError(String(e));
  }
}

async function doConvert(container: string): Promise<void> {
  if (!video || isBusy()) return;
  if (convertBtn) convertBtn.disabled = true;
  lastConvertOutput = null;
  setHidden("convert-reveal-btn", true);
  setConvertProgress(0);
  setConvertStatus("Convirtiendo… 0%", false);
  try {
    const queued = await remuxRun(video.path, container, outputDir);
    convertJobId = queued.job_id;
    renderSegments();
    syncBusyControls();
    flushEarlyEvent(queued.job_id);
  } catch (e) {
    setConvertStatus(`✗ ${String(e)}`, true);
    setConvertProgress(null);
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
  const cutOrMergeBusy = mergeJobId !== null || rows.some((r) => r.status === "running");
  if (cutBtn && !cutOrMergeBusy) {
    cutBtn.disabled = busy || rows.length === 0;
    cutBtn.textContent = "Cortar";
    updateCutButtonLabel();
  }

  rows.forEach((row, i) => {
    const seg = row.segment;
    const li = document.createElement("li");
    li.className = "seg-item";
    if (row.jobId !== undefined) {
      li.dataset.jobId = String(row.jobId);
    }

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

    li.append(times, dur, lbl);

    if (row.status === "running") {
      const bar = document.createElement("div");
      bar.className = "progress-bar";
      const fill = document.createElement("div");
      fill.className = "progress-fill";
      fill.style.width = `${row.progressPct ?? 0}%`;
      bar.appendChild(fill);
      li.append(bar);
    }

    li.append(status);

    if (row.status === "done" && row.output) {
      const outPath = row.output;
      const reveal = document.createElement("button");
      reveal.className = "secondary small";
      reveal.type = "button";
      reveal.textContent = "Abrir carpeta";
      reveal.addEventListener("click", () => void revealOutput(outPath));
      li.append(reveal);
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

    li.append(del);
    list.appendChild(li);
  });
}

function statusText(row: SegmentRow): string {
  const sizeStr = (bytes?: number) => (bytes ? `(${formatBytes(bytes)})` : "");
  switch (row.status) {
    case "pending":
      return row.estimatedBytes ? `~ ${formatBytes(row.estimatedBytes)}` : "…";
    case "running": {
      const pct = row.progressPct !== undefined ? ` ${row.progressPct}%` : "";
      const spd = row.speed && row.speed > 0 ? ` · ${row.speed.toFixed(1)}x` : "";
      return `cortando${pct}${spd}`;
    }
    case "done": {
      const out = row.output ? shortName(row.output) : "✓";
      return `✓ ${out} ${sizeStr(row.actualBytes)}`.trim();
    }
    case "error":
      return row.error ? `✗ ${row.error.slice(0, 30)}` : "✗ error";
    case "cancelled":
      return "cancelado";
  }
}

async function revealOutput(path: string): Promise<void> {
  try {
    await revealItemInDir(path);
  } catch (e) {
    showError(`No se pudo abrir la carpeta: ${String(e)}`);
  }
}

function setConvertProgress(percent: number | null): void {
  const bar = document.getElementById("convert-progress");
  const fill = document.getElementById("convert-progress-fill") as HTMLElement | null;
  if (!bar || !fill) return;
  if (percent === null) {
    bar.classList.add("hidden");
    fill.style.width = "0%";
  } else {
    bar.classList.remove("hidden");
    fill.style.width = `${Math.max(0, Math.min(100, Math.round(percent)))}%`;
  }
}

function setMergeProgress(percent: number | null): void {
  const bar = document.getElementById("merge-progress");
  const fill = document.getElementById("merge-progress-fill") as HTMLElement | null;
  if (!bar || !fill) return;
  if (percent === null) {
    bar.classList.add("hidden");
    fill.style.width = "0%";
  } else {
    bar.classList.remove("hidden");
    fill.style.width = `${Math.max(0, Math.min(100, Math.round(percent)))}%`;
  }
}

function setMergeStatus(msg: string, isError: boolean): void {
  const el = document.getElementById("merge-status");
  if (!el) return;
  el.textContent = msg;
  el.classList.toggle("error", isError && msg.startsWith("✗"));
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

function showNearestKeyframe(row: SegmentRow): void {
  if (!video || video.keyframes_ms.length === 0) return;
  const { start_ms, end_ms } = row.segment;
  const bounds = findNearestKeyframes(video.keyframes_ms, start_ms, end_ms, video.duration_ms);
  if (!bounds) return;

  const { beforeStart, afterEnd } = bounds;
  const exact = beforeStart === start_ms && afterEnd === end_ms;
  if (exact) {
    pendingKeyframeSnap = null;
    setText("nearest-kf", `✓ El segmento coincide exactamente con keyframes (${formatTime(beforeStart)} → ${formatTime(afterEnd)}).`);
    setHidden("snap-kf-btn", true);
  } else {
    pendingKeyframeSnap = afterEnd > beforeStart ? { row, beforeStart, afterEnd } : null;
    setText(
      "nearest-kf",
      `Sin recodificar se cortaría entre keyframes: ${formatTime(beforeStart)} → ${formatTime(afterEnd)}.`
    );
    setHidden("snap-kf-btn", !pendingKeyframeSnap);
  }
  setHidden("nearest-kf-row", false);
}

function onSnapToKeyframes(): void {
  if (!video || !pendingKeyframeSnap || isBusy()) return;
  const { row, beforeStart, afterEnd } = pendingKeyframeSnap;
  if (!rows.includes(row)) {
    pendingKeyframeSnap = null;
    setHidden("snap-kf-btn", true);
    return;
  }
  row.segment.start_ms = beforeStart;
  row.segment.end_ms = afterEnd;
  row.estimatedBytes = estimateBytes(beforeStart, afterEnd);
  row.status = "pending";
  pendingKeyframeSnap = null;
  setText(
    "nearest-kf",
    `✓ Segmento ajustado exactamente a keyframes (${formatTime(beforeStart)} → ${formatTime(afterEnd)}).`
  );
  setHidden("snap-kf-btn", true);
  renderSegments();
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
  viewer.setVideo(null);
  setHidden("drop-empty", false);
  setHidden("info", true);
  setHidden("segment-form", true);
  setHidden("segments-section", true);
  setHidden("divide-card", true);
}
