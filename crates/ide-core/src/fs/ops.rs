//! Operazioni sui file del progetto.

use std::path::Path;

use super::{resolve, write_atomic};
use crate::protocol::{Error, Result};

pub fn create(root: &Path, path: &str, dir: bool) -> Result<()> {
    let full = resolve(root, path)?;
    if full.symlink_metadata().is_ok() {
        return Err(Error::new("exists", format!("{path} esiste già")));
    }
    if dir {
        std::fs::create_dir_all(full)?;
    } else {
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::File::create_new(full)?;
    }
    Ok(())
}

/// Rinomina o sposta, senza mai sovrascrivere.
pub fn rename(root: &Path, from: &str, to: &str) -> Result<()> {
    let source = resolve(root, from)?;
    let target = resolve(root, to)?;
    if is_within(to, from) {
        return Err(Error::invalid("non si può spostare una cartella dentro sé stessa"));
    }
    source.symlink_metadata()?;
    // Sui filesystem senza distinzione di maiuscole, `a` e `A` sono lo stesso file.
    let same = source.canonicalize().ok() == target.canonicalize().ok();
    if target.symlink_metadata().is_ok() && !same {
        return Err(Error::new("exists", format!("{to} esiste già")));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(source, target)?;
    Ok(())
}

/// Sposta nel cestino, oppure elimina definitivamente se `permanent`.
pub fn delete(root: &Path, path: &str, permanent: bool) -> Result<()> {
    let full = resolve(root, path)?;
    let meta = full.symlink_metadata()?;
    if !permanent {
        return trash::delete(&full)
            .map_err(|e| Error::new("no-trash", format!("impossibile usare il cestino: {e}")));
    }
    if meta.is_dir() {
        std::fs::remove_dir_all(full)?;
    } else {
        std::fs::remove_file(full)?;
    }
    Ok(())
}

pub fn upload(root: &Path, path: &str, data: &[u8], overwrite: bool) -> Result<()> {
    let full = resolve(root, path)?;
    if !overwrite && full.symlink_metadata().is_ok() {
        return Err(Error::new("exists", format!("{path} esiste già")));
    }
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_atomic(&full, data)
}

/// `path` è `base` o un suo discendente.
pub fn is_within(path: &str, base: &str) -> bool {
    path.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
