//! Implementazione di `World` e `IdeWorld`.
//!
//! Ogni compilazione o richiesta IDE lavora su una [`Snapshot`] immutabile:
//! l'utente può continuare a scrivere senza bloccare né alterare il calcolo.

pub mod packages;
pub mod paths;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use typst::diag::{FileError, FileResult};
use typst::ecow::EcoString;
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::package::PackageSpec;
use typst::syntax::{FileId, Source, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_ide::IdeWorld;
use typst_kit::datetime::Time;
use typst_kit::downloader::SystemDownloader;
use typst_kit::fonts::{self, FontStore};
use typst_kit::packages::SystemPackages;

pub use paths::{id_to_path, path_to_id};

const USER_AGENT: &str = concat!("typst-ide/", env!("CARGO_PKG_VERSION"));

/// Stato costoso e condiviso tra tutti i progetti.
pub struct Environment {
    library: LazyHash<Library>,
    pub packages: SystemPackages,
    pub catalog: packages::Catalog,
    pub downloader: SystemDownloader,
    system_fonts: bool,
}

impl Environment {
    pub fn new(system_fonts: bool) -> Self {
        Self {
            library: LazyHash::new(Library::default()),
            packages: SystemPackages::new(SystemDownloader::new(USER_AGENT)),
            catalog: packages::Catalog::default(),
            downloader: SystemDownloader::new(USER_AGENT),
            system_fonts,
        }
    }

    /// Font del progetto, poi di sistema, poi quelli incorporati in Typst.
    pub fn load_fonts(&self, root: &Path) -> FontStore {
        let mut store = FontStore::new();
        store.extend(fonts::scan(root));
        if self.system_fonts {
            store.extend(fonts::system());
        }
        store.extend(fonts::embedded());
        store
    }
}

type Slot = Arc<OnceLock<FileResult<Bytes>>>;
type SourceSlot = Arc<OnceLock<FileResult<Source>>>;

/// File letti da disco. Condiviso tra snapshot finché nulla cambia; alla prima
/// modifica esterna se ne crea uno nuovo, così le snapshot in uso restano
/// coerenti.
#[derive(Default)]
pub struct DiskCache {
    files: Mutex<HashMap<FileId, Slot>>,
    sources: Mutex<HashMap<FileId, SourceSlot>>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub env: Arc<Environment>,
    pub fonts: Arc<FontStore>,
    pub root: Arc<PathBuf>,
    pub main: FileId,
    /// Documenti aperti nell'editor: prevalgono sul disco.
    pub overlay: Arc<HashMap<FileId, Source>>,
    pub disk: Arc<DiskCache>,
    pub time: Arc<Time>,
    /// Riempito solo per le richieste di completamento che lo usano.
    pub package_list: packages::PackageList,
}

impl Snapshot {
    /// Percorso reale di un file del progetto o di un pacchetto (scaricandolo
    /// se necessario).
    pub fn real_path(&self, id: FileId) -> FileResult<PathBuf> {
        match id.root() {
            VirtualRoot::Project => {
                id.vpath().realize(&self.root).map_err(|_| FileError::AccessDenied)
            }
            VirtualRoot::Package(spec) => {
                let root = self.env.packages.obtain(spec)?;
                root.resolve(id.vpath())
            }
        }
    }

    fn read(&self, id: FileId) -> FileResult<Bytes> {
        let path = self.real_path(id)?;
        let meta = std::fs::metadata(&path).map_err(|e| FileError::from_io(e, &path))?;
        if meta.is_dir() {
            return Err(FileError::IsDirectory);
        }
        let data = std::fs::read(&path).map_err(|e| FileError::from_io(e, &path))?;
        Ok(Bytes::new(data))
    }
}

impl World for Snapshot {
    fn library(&self) -> &LazyHash<Library> {
        &self.env.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if let Some(source) = self.overlay.get(&id) {
            return Ok(source.clone());
        }
        let slot = self.disk.sources.lock().unwrap().entry(id).or_default().clone();
        slot.get_or_init(|| {
            let bytes = self.file(id)?;
            let data = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            let text = std::str::from_utf8(data).map_err(|_| FileError::InvalidUtf8)?;
            Ok(Source::new(id, text.into()))
        })
        .clone()
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if let Some(source) = self.overlay.get(&id) {
            return Ok(Bytes::from_string(source.clone()));
        }
        let slot = self.disk.files.lock().unwrap().entry(id).or_default().clone();
        slot.get_or_init(|| self.read(id)).clone()
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        self.time.today(offset)
    }
}

impl IdeWorld for Snapshot {
    fn upcast(&self) -> &dyn World {
        self
    }

    fn packages(&self) -> &[(PackageSpec, Option<EcoString>)] {
        &self.package_list
    }

    fn files(&self) -> Vec<FileId> {
        crate::fs::tree(&self.root)
            .into_iter()
            .filter(|entry| !entry.dir)
            .filter_map(|entry| path_to_id(&entry.path).ok())
            .collect()
    }
}
