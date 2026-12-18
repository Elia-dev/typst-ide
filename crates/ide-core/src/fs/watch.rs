//! Osserva la cartella di progetto e raggruppa gli eventi ravvicinati.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use super::is_ignored;
use crate::protocol::{Error, Result};

const QUIET: Duration = Duration::from_millis(150);
const MAX_BATCH: usize = 2000;

/// Richiama `on_change` con i percorsi relativi modificati. L'osservazione dura
/// finché l'oggetto restituito esiste.
pub fn watch(
    root: &Path,
    on_change: impl Fn(Vec<String>) + Send + 'static,
) -> Result<RecommendedWatcher> {
    let (sender, receiver) = channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        for path in event.paths {
            let _ = sender.send(path);
        }
    })
    .map_err(|e| Error::new("watch", e.to_string()))?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| Error::new("watch", e.to_string()))?;

    let root = root.to_path_buf();
    std::thread::spawn(move || {
        while let Ok(first) = receiver.recv() {
            let mut paths = BTreeSet::new();
            paths.extend(relative(&root, &first));
            loop {
                match receiver.recv_timeout(QUIET) {
                    Ok(path) => {
                        paths.extend(relative(&root, &path));
                        if paths.len() >= MAX_BATCH {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => break,
                    // Il watcher è stato distrutto: progetto chiuso.
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            if !paths.is_empty() {
                on_change(paths.into_iter().collect());
            }
        }
    });
    Ok(watcher)
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.strip_prefix(root).ok()?.components() {
        let name = part.as_os_str().to_str()?;
        if is_ignored(name) {
            return None;
        }
        parts.push(name);
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}
