// === models/mod.rs: punto de entrada del módulo `models` ===
//
// CONCEPTO RUST: módulos y visibilidad.
// `pub mod video;` declara un submódulo y lo hace público (accesible desde fuera
// de `models`). Sin `pub`, el módulo sería privado y solo usable dentro de `models`.
// Los archivos se organizan en carpetas que reflejan la jerarquía de módulos.

pub mod profile;
pub mod segment;
pub mod video;

// Re-exportamos los tipos principales para usarlos como `models::VideoInfo`
// en lugar del camino largo `models::video::VideoInfo`.
pub use profile::ExportProfile;
pub use segment::Segment;
pub use video::{StreamInfo, VideoInfo};
