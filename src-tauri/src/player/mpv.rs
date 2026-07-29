// === player/mpv.rs: wrapper de libmpv-rs ===
//
// (IMPLEMENTACIÓN DIFERIDA A LA FASE 6)
//
// NOTA DIDÁCTICA — por qué este archivo está vacío por ahora:
// libmpv es una librería C con un event loop síncrono. Integrarla requiere:
//   1. Añadir la dependencia `libmpv-rs` al Cargo.toml.
//   2. Empaquetar `mpv-2.dll` en resources/ (lo haremos en la Fase 6).
//   3. Lanzar un hilo dedicado para el event loop (libmpv bloquea).
//
// Dejar el módulo declarado pero vacío permite ir compilando el resto del
// proyecto sin que el árbol de módulos se rompa. Cuando llegue la Fase 6,
// rellenaremos aquí el `MpvPlayer` con `libmpv::Mpv`, canales `mpsc`, etc.
