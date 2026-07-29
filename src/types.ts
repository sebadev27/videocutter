// Tipos TypeScript que espejan los structs de Rust (models/).
// Mantenerlos sincronizados es importante: Tauri serializa el JSON entre
// Rust y JS, y estos tipos dan autocompletado y seguridad en el frontend.

export interface StreamInfo {
  index: number;
  codec_type: string; // "video" | "audio" | "subtitle"
  codec_name: string; // "h264", "hevc", "av1", "aac", "opus"...
  language: string | null;
}

export interface VideoInfo {
  path: string;
  duration_ms: number;
  container: string;
  streams: StreamInfo[];
  keyframes_ms: number[];
}

export interface Segment {
  start_ms: number;
  end_ms: number;
  label: string | null;
}
