//! Core dell'IDE: indipendente dal trasporto.
//!
//! L'unico punto d'ingresso è [`Engine`]: riceve richieste `(metodo, parametri)`
//! e pubblica eventi su un canale. Un server WebSocket o un guscio Tauri devono
//! solo inoltrare i messaggi.

pub mod compile;
mod engine;
pub mod fs;
mod project;
pub mod protocol;
pub mod services;
pub mod text;
pub mod world;

pub use engine::{Deferred, Engine, EngineOptions};
