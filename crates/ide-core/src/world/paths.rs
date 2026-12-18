//! Corrispondenza tra `FileId` e le stringhe di percorso del protocollo:
//! `cartella/file.typ` per il progetto, `@ns/nome:1.0.0/file.typ` per i
//! pacchetti.

use typst::syntax::package::PackageSpec;
use typst::syntax::{FileId, RootedPath, VirtualPath, VirtualRoot};

use crate::protocol::{Error, Result};

pub fn path_to_id(path: &str) -> Result<FileId> {
    let invalid = || Error::invalid(format!("percorso non valido: {path:?}"));
    let (root, rest) = match path.strip_prefix('@') {
        Some(_) => {
            let colon = path.find(':').ok_or_else(invalid)?;
            let slash = path[colon..].find('/').ok_or_else(invalid)? + colon;
            let spec: PackageSpec = path[..slash].parse().map_err(|_| invalid())?;
            (VirtualRoot::Package(spec), &path[slash + 1..])
        }
        None => (VirtualRoot::Project, path),
    };
    let vpath = VirtualPath::new(rest).map_err(|_| invalid())?;
    Ok(RootedPath::new(root, vpath).intern())
}

pub fn id_to_path(id: FileId) -> String {
    let rest = id.vpath().get_without_slash();
    match id.root() {
        VirtualRoot::Project => rest.to_string(),
        VirtualRoot::Package(spec) => format!("{spec}/{rest}"),
    }
}
