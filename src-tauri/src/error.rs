// === error.rs: gestión centralizada de errores ===
//
// CONCEPTO RUST: `Result<T, E>` y el patrón de errores con `thiserror`.
//
// En Rust, las funciones que pueden fallar devuelven `Result<T, E>` en lugar de
// lanzar excepciones. `T` es el tipo de éxito y `E` el tipo de error. Esto fuerza
// a tratar el error explícitamente en cada call site (no hay excepciones silenciosas).
//
// `thiserror` es un derive macro que implementa automáticamente `std::error::Error`
// y `Display` para un enum de errores. Así centralizamos todos los tipos de error
// de la app en un solo lugar y los convertimos a mensajes claros en español.

use thiserror::Error;

/// Tipo de error único de la aplicación.
/// Cada variante representa una categoría de fallo. `#[from]` convierte automáticamente
/// otros errores (ej. io::Error) en esta variante, evitando `.map_err` manuales.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("No se pudo acceder al archivo: {0}")]
    Io(#[from] std::io::Error),

    #[error("FFmpeg reportó un error: {0}")]
    Ffmpeg(String),

    #[error("Formato de video no soportado: {0}")]
    UnsupportedFormat(String),

    #[error("Operación cancelada por el usuario")]
    Cancelled,

    #[error("Error inesperado: {0}")]
    Other(String),
}

/// Alias de conveniencia: `AppResult<T>` = `Result<T, AppError>`.
/// Así las firmas de funciones quedan más legibles.
pub type AppResult<T> = Result<T, AppError>;

// === Integración de AppError con Tauri ===
//
// CONCEPTO RUST: implementar un trait manualmente (impl block).
// Tauri exige que el error devuelto por un comando sea serializable (para
// enviarlo al frontend). thiserror no genera Serialize porque `io::Error`
// no lo implementa, así que lo hacemos a mano: serializamos el mensaje
// de error (Display) como string. El frontend recibirá el texto en español.
impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
