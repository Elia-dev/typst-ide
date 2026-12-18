//! Accesso alla cartella di progetto. Tutti i percorsi scambiati con il
//! frontend sono relativi alla radice, con `/` come separatore.

pub mod ops;
pub mod watch;

use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::protocol::{Error, Result};

/// Cartelle che non compaiono nell'albero e non vengono osservate.
const IGNORED_DIRS: &[&str] = &["target", "node_modules"];
const MAX_ENTRIES: usize = 10_000;

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub dir: bool,
}

/// File e cartelle nascosti o ignorati.
pub fn is_ignored(name: &str) -> bool {
    name.starts_with('.') || IGNORED_DIRS.contains(&name)
}

/// Risolve un percorso relativo impedendo di uscire dalla radice, anche
/// tramite `..` o collegamenti simbolici.
pub fn resolve(root: &Path, relative: &str) -> Result<PathBuf> {
    let rel = Path::new(relative);
    if relative.is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(Error::invalid(format!("percorso non valido: {relative:?}")));
    }

    let full = root.join(rel);
    let canonical_root = root.canonicalize()?;
    // Si verifica il più profondo antenato esistente.
    let mut probe = full.as_path();
    while probe.symlink_metadata().is_err() {
        probe = probe.parent().ok_or_else(|| Error::invalid("percorso non valido"))?;
    }
    let real = probe
        .canonicalize()
        .map_err(|_| Error::invalid("collegamento simbolico non risolvibile"))?;
    if !real.starts_with(&canonical_root) {
        return Err(Error::invalid("il percorso esce dalla cartella di progetto"));
    }
    Ok(full)
}

/// Elenco ricorsivo: cartelle prima dei file, in ordine alfabetico.
pub fn tree(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    walk(root, "", &mut out);
    out
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<Entry>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(bool, String)> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if is_ignored(&name) {
                return None;
            }
            // I collegamenti a cartelle non vengono seguiti (evita cicli).
            let is_dir = e.file_type().ok()?.is_dir();
            Some((is_dir, name))
        })
        .collect();
    entries.sort_by_key(|(dir, name)| (!dir, name.to_lowercase()));

    for (is_dir, name) in entries {
        if out.len() >= MAX_ENTRIES {
            return;
        }
        let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        out.push(Entry { path: path.clone(), name: name.clone(), dir: is_dir });
        if is_dir {
            walk(&dir.join(&name), &path, out);
        }
    }
}

/// Scrittura atomica: file temporaneo nascosto accanto, poi rinomina. Conserva
/// i permessi e non sostituisce un collegamento simbolico con un file.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = target.with_file_name(format!(".{name}.ide-tmp"));
    std::fs::write(&tmp, data)?;
    if let Ok(meta) = std::fs::metadata(&target) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_rejects_escapes() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["", "../x", "a/../../x", "/etc/passwd", "./a"] {
            assert!(resolve(dir.path(), bad).is_err(), "{bad}");
        }
        assert!(resolve(dir.path(), "a/b.typ").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn resolve_rejects_symlinks_leaving_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("out")).unwrap();
        std::os::unix::fs::symlink("/nonexistent/x", dir.path().join("dangling")).unwrap();
        assert!(resolve(dir.path(), "out/file").is_err());
        assert!(resolve(dir.path(), "dangling").is_err());
    }
}
