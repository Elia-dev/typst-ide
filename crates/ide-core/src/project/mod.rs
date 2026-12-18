//! Stato persistente dell'applicazione: progetti recenti, file principale di
//! ciascuno e impostazioni dell'interfaccia.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::protocol::{Error, Result};

const MAX_RECENT: usize = 12;

const TEMPLATE: &str =
    "#set page(paper: \"a4\")\n#set text(lang: \"it\")\n\n= Nuovo documento\n\nScrivi qui.\n";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// Dal più recente.
    recent: Vec<String>,
    main: BTreeMap<String, String>,
    settings: Map<String, Value>,
}

pub struct Store {
    file: Option<PathBuf>,
    state: State,
}

impl Store {
    pub fn load(dir: Option<PathBuf>) -> Self {
        let dir = dir.or_else(|| {
            directories::ProjectDirs::from("", "", "typst-ide")
                .map(|d| d.config_dir().to_path_buf())
        });
        let file = dir.map(|d| d.join("state.json"));
        let state = file
            .as_ref()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self { file, state }
    }

    /// Il mancato salvataggio delle preferenze non deve fermare il lavoro.
    fn persist(&self) {
        let Some(file) = &self.file else { return };
        let result =
            file.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(Error::from).and_then(
                |()| {
                    let data = serde_json::to_vec_pretty(&self.state).unwrap_or_default();
                    crate::fs::write_atomic(file, &data)
                },
            );
        if let Err(err) = result {
            eprintln!("impossibile salvare le impostazioni: {err}");
        }
    }

    /// Progetti recenti ancora esistenti.
    pub fn recent(&self) -> Vec<&String> {
        self.state.recent.iter().filter(|p| Path::new(p).is_dir()).collect()
    }

    pub fn opened(&mut self, root: &str) {
        self.state.recent.retain(|p| p != root);
        self.state.recent.insert(0, root.to_string());
        self.state.recent.truncate(MAX_RECENT);
        self.persist();
    }

    pub fn main_of(&self, root: &str) -> Option<&str> {
        self.state.main.get(root).map(String::as_str)
    }

    pub fn set_main(&mut self, root: &str, main: &str) {
        self.state.main.insert(root.to_string(), main.to_string());
        self.persist();
    }

    pub fn settings(&self) -> &Map<String, Value> {
        &self.state.settings
    }

    pub fn update_settings(&mut self, changes: Map<String, Value>) {
        self.state.settings.extend(changes);
        self.persist();
    }
}

/// Crea `parent/name` con un `main.typ` di partenza.
pub fn create(parent: &str, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) {
        return Err(Error::invalid("nome di progetto non valido"));
    }
    let root = Path::new(parent).join(name);
    if root.read_dir().is_ok_and(|mut d| d.next().is_some()) {
        return Err(Error::new("exists", "la cartella esiste già e non è vuota"));
    }
    std::fs::create_dir_all(&root)?;
    std::fs::write(root.join("main.typ"), TEMPLATE)?;
    Ok(root)
}

/// Sottocartelle di `path` (o della home), per scegliere un progetto.
pub fn browse(path: Option<&str>) -> Result<Value> {
    let dir = match path {
        Some(p) => PathBuf::from(p),
        None => directories::UserDirs::new()
            .map(|d| d.home_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("/")),
    };
    let dir = dir.canonicalize()?;
    let mut dirs: Vec<String> = std::fs::read_dir(&dir)?
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    dirs.sort_by_key(|n| n.to_lowercase());
    Ok(serde_json::json!({
        "path": dir.display().to_string(),
        "parent": dir.parent().map(|p| p.display().to_string()),
        "dirs": dirs.iter().map(|name| serde_json::json!({
            "name": name,
            "path": dir.join(name).display().to_string(),
        })).collect::<Vec<_>>(),
    }))
}
