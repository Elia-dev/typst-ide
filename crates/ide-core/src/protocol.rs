//! Tipi dei messaggi scambiati con il frontend.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Richiesta `{id, method, params}`.
#[derive(Debug, Deserialize)]
pub struct Request {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

/// Evento `{event, data}` spontaneo dal backend.
#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub event: &'static str,
    pub data: Value,
}

/// Errore restituito al frontend.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Error {
    /// Codice stabile su cui il frontend può decidere (`conflict`, `stale`…).
    pub code: &'static str,
    pub message: String,
}

impl Error {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("not-found", message)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        let code = match err.kind() {
            std::io::ErrorKind::NotFound => "not-found",
            std::io::ErrorKind::AlreadyExists => "exists",
            _ => "io",
        };
        Self::new(code, err.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Modifica a un documento; gli offset sono in unità UTF-16 e si riferiscono al
/// testo risultante dalle modifiche precedenti della stessa lista.
#[derive(Debug, Deserialize)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub insert: String,
}
