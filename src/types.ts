// Tipos TypeScript que espejan los structs de Rust (models/ + commands/convert.rs).
// Mantenerlos sincronizados es importante: Tauri serializa el JSON entre
// Rust y JS, y estos tipos dan autocompletado y seguridad en el frontend.

export interface StreamInfo {
  index: number;
  codec_type: string; // "video" | "audio" | "subtitle"
  codec_name: string; // "h264", "hevc", "av1", "aac", "opus"...
  language: string | null;
  attached_pic?: boolean;
}

export interface VideoInfo {
  path: string;
  duration_ms: number;
  container: string;
  size_bytes: number;
  streams: StreamInfo[];
  keyframes_ms: number[];
  fps?: number | null;
}

export interface Segment {
  start_ms: number;
  end_ms: number;
  label: string | null;
}

/** Trabajo encolado devuelto por `cut_segments` y `remux_run`. */
export interface QueuedJob {
  job_id: number;
  output: string;
}

/** Payload del evento "cut-progress" emitido en tiempo real durante ffmpeg. */
export interface CutProgressEvent {
  job_id: number;
  percent: number;
  time_ms: number;
  speed: number;
}

/** Payload del evento "cut-done" (con ID único y tamaño real del archivo generado). */
export interface CutDoneEvent {
  job_id: number;
  output: string;
  size_bytes: number;
}

/** Payload del evento "cut-error" emitido por el worker de Rust. */
export interface CutErrorEvent {
  job_id: number;
  output: string;
  error: string;
}

/** Payload del evento "cut-cancelled" cuando el usuario detiene un trabajo. */
export interface CutCancelledEvent {
  job_id: number;
}

/** Estado de un segmento durante el corte. */
export type CutStatus = "pending" | "running" | "done" | "error" | "cancelled";

/** Fila de la lista de segmentos con estado de corte asociado. */
export interface SegmentRow {
  segment: Segment;
  jobId?: number;
  output?: string;
  status: CutStatus;
  error?: string;
  /** Porcentaje de progreso en vivo [0..100] mientras status === "running". */
  progressPct?: number;
  /** Velocidad reportada por ffmpeg (ej. 4.2x). */
  speed?: number;
  /** Tamaño estimado (bytes) para corte sin recodificar. */
  estimatedBytes?: number;
  /** Tamaño real (bytes) tras el corte (del evento cut-done). */
  actualBytes?: number;
}

/** Vista de un stream en el preview de remux (espejo de commands/convert.rs). */
export interface StreamActionView {
  index: number;
  codec_type: string;
  codec_name: string;
  action: string; // "copy" | "transcode:<codec>" | "drop"
}

/** Preview de un remux: ruta de salida + acciones por stream + banderas. */
export interface RemuxPreview {
  output_path: string;
  all_copy: boolean;
  needs_video_reencode: boolean;
  streams: StreamActionView[];
}
