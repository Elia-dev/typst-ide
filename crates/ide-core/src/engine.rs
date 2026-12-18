//! Stato della sessione e smistamento delle richieste.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use typst::syntax::{FileId, Source, VirtualRoot};
use typst_kit::datetime::Time;
use typst_kit::fonts::FontStore;

use crate::compile::{self, Compiled};
use crate::fs::{self, ops};
use crate::project::{self, Store};
use crate::protocol::{Change, Error, Event, Result};
use crate::services::export::{Format, export};
use crate::services::{complete, hover, jump, signature};
use crate::text::utf16_to_byte;
use crate::world::{DiskCache, Environment, Snapshot, id_to_path, path_to_id};

/// Lavoro da eseguire fuori dal ciclo dei messaggi: lo stato necessario è già
/// stato catturato, quindi l'ordine rispetto alle modifiche è garantito.
pub type Deferred = Box<dyn FnOnce() -> Result<Value> + Send>;

type EventSink = Box<dyn Fn(Event) + Send + Sync>;

pub struct EngineOptions {
    /// I test li disattivano per essere rapidi e ripetibili.
    pub system_fonts: bool,
    /// Cartella delle impostazioni; `None` usa quella di sistema.
    pub config_dir: Option<PathBuf>,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self { system_fonts: true, config_dir: None }
    }
}

struct Document {
    source: Source,
    /// Ultimo contenuto noto su disco.
    saved: String,
    version: u64,
}

struct Project {
    /// Distingue progetti successivi.
    serial: u64,
    root: Arc<PathBuf>,
    main: Option<FileId>,
    fonts: Arc<FontStore>,
    disk: Arc<DiskCache>,
    docs: HashMap<FileId, Document>,
    revision: u64,
    compiled: Option<Compiled>,
    /// Mantiene viva l'osservazione del filesystem.
    _watcher: Option<notify::RecommendedWatcher>,
}

pub(crate) struct Shared {
    env: Arc<Environment>,
    project: Mutex<Option<Project>>,
    sink: EventSink,
    dirty: Sender<()>,
    store: Mutex<Store>,
}

impl Shared {
    pub(crate) fn emit(&self, event: &'static str, data: Value) {
        (self.sink)(Event { event, data });
    }

    /// Segnala al thread di compilazione che qualcosa è cambiato.
    fn touch(&self, project: &mut Project) {
        project.revision += 1;
        let _ = self.dirty.send(());
    }

    fn snapshot_of(&self, project: &Project) -> Option<Snapshot> {
        Some(Snapshot {
            env: self.env.clone(),
            fonts: project.fonts.clone(),
            root: project.root.clone(),
            main: project.main?,
            overlay: Arc::new(
                project.docs.iter().map(|(&id, doc)| (id, doc.source.clone())).collect(),
            ),
            disk: project.disk.clone(),
            time: Arc::new(Time::system()),
            package_list: Arc::default(),
        })
    }

    pub(crate) fn compile_input(&self) -> Option<(Snapshot, u64, u64)> {
        let guard = self.project.lock().unwrap();
        let project = guard.as_ref()?;
        Some((self.snapshot_of(project)?, project.revision, project.serial))
    }

    /// Versione dei documenti aperti contenuti nella snapshot: il frontend
    /// applica le posizioni solo se il suo buffer è ancora quello.
    pub(crate) fn document_versions(&self, snapshot: &Snapshot) -> HashMap<String, u64> {
        let guard = self.project.lock().unwrap();
        let Some(project) = guard.as_ref() else { return HashMap::new() };
        project
            .docs
            .iter()
            .filter(|(id, doc)| {
                snapshot.overlay.get(id).is_some_and(|s| s.text() == doc.source.text())
            })
            .map(|(&id, doc)| (id_to_path(id), doc.version))
            .collect()
    }

    pub(crate) fn is_current_project(&self, serial: u64) -> bool {
        self.project.lock().unwrap().as_ref().is_some_and(|p| p.serial == serial)
    }

    pub(crate) fn store_compiled(&self, compiled: Compiled) {
        if let Some(project) = self.project.lock().unwrap().as_mut() {
            project.compiled = Some(compiled);
        }
    }
}

impl Shared {
    /// Dopo un cambiamento nella cartella: invalida le cache, sistema il file
    /// principale, avvisa il frontend e ricompila.
    fn files_changed(&self, project: &mut Project) -> Value {
        project.disk = Arc::default();
        let main_exists =
            project.main.is_some_and(|id| project.root.join(id_to_path(id)).is_file());
        if !main_exists {
            project.main = default_main(&project.root).and_then(|m| path_to_id(&m).ok());
        }
        self.touch(project);
        let info = project_info(project);
        self.emit("fs.changed", info.clone());
        info
    }

    fn external_changes(&self, serial: u64, paths: &[String]) {
        let mut guard = self.project.lock().unwrap();
        let Some(project) = guard.as_mut().filter(|p| p.serial == serial) else { return };
        if paths.iter().any(|p| is_font(p)) {
            project.fonts = Arc::new(self.env.load_fonts(&project.root));
        }
        let mut external = Vec::new();
        for (&id, doc) in &project.docs {
            let path = id_to_path(id);
            if path.starts_with('@') {
                continue;
            }
            // Un salvataggio dell'IDE lascia il disco uguale a `saved`.
            match std::fs::read(project.root.join(&path)) {
                Ok(data) if data == doc.saved.as_bytes() => {}
                Ok(_) => external.push(json!({ "path": path, "kind": "changed" })),
                Err(_) => external.push(json!({ "path": path, "kind": "deleted" })),
            }
        }
        self.files_changed(project);
        for change in external {
            self.emit("doc.externalChange", change);
        }
    }
}

fn is_font(path: &str) -> bool {
    let lower = path.to_lowercase();
    [".ttf", ".otf", ".ttc", ".otc"].iter().any(|ext| lower.ends_with(ext))
}

pub struct Engine {
    shared: Arc<Shared>,
    serial: Mutex<u64>,
}

impl Engine {
    pub fn new(options: EngineOptions, sink: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let (dirty, receiver) = channel();
        let shared = Arc::new(Shared {
            env: Arc::new(Environment::new(options.system_fonts)),
            project: Mutex::new(None),
            sink: Box::new(sink),
            dirty,
            store: Mutex::new(Store::load(options.config_dir)),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::Builder::new()
            .name("compile".into())
            // Documenti molto annidati richiedono più stack del predefinito.
            .stack_size(16 * 1024 * 1024)
            .spawn(move || compile::run(weak, receiver))
            .expect("impossibile avviare il thread di compilazione");
        Self { shared, serial: Mutex::new(0) }
    }

    /// Esegue una richiesta fino in fondo (comodo per test e integrazioni).
    pub fn request(&self, method: &str, params: Value) -> Result<Value> {
        self.handle(method, params)?()
    }

    /// Applica subito le modifiche di stato e restituisce il lavoro restante.
    /// Va chiamato nell'ordine di arrivo dei messaggi.
    pub fn handle(&self, method: &str, params: Value) -> Result<Deferred> {
        match method {
            "project.open" => {
                let p: OpenProject = parse(params)?;
                ready(self.open_project(p)?)
            }
            "project.current" => {
                let guard = self.shared.project.lock().unwrap();
                ready(guard.as_ref().map_or(Value::Null, project_info))
            }
            "project.create" => {
                let p: CreateProject = parse(params)?;
                let root = project::create(&p.parent, &p.name)?;
                ready(self.open_project(OpenProject { path: root.display().to_string() })?)
            }
            "project.recent" => ready(json!(self.shared.store.lock().unwrap().recent())),
            "project.setMain" => {
                let p: PathParam = parse(params)?;
                self.with_project(|shared, project| {
                    if !p.path.ends_with(".typ") || !fs::resolve(&project.root, &p.path)?.is_file()
                    {
                        return Err(Error::invalid("il file principale deve essere un file .typ"));
                    }
                    project.main = Some(path_to_id(&p.path)?);
                    let root = project.root.display().to_string();
                    shared.store.lock().unwrap().set_main(&root, &p.path);
                    shared.touch(project);
                    ready(Value::Null)
                })
            }
            "dir.browse" => {
                let p: Browse = parse(params)?;
                Ok(Box::new(move || project::browse(p.path.as_deref())))
            }
            "settings.get" => ready(json!(self.shared.store.lock().unwrap().settings())),
            "settings.set" => {
                let p = parse(params)?;
                self.shared.store.lock().unwrap().update_settings(p);
                ready(Value::Null)
            }
            "fs.create" => {
                let p: FsCreate = parse(params)?;
                self.with_project(|shared, project| {
                    ops::create(&project.root, &p.path, p.dir)?;
                    ready(shared.files_changed(project))
                })
            }
            "fs.rename" => {
                let p: FsRename = parse(params)?;
                self.with_project(|shared, project| {
                    ops::rename(&project.root, &p.from, &p.to)?;
                    project.docs.retain(|&id, _| !ops::is_within(&id_to_path(id), &p.from));
                    if let Some(main) = project.main.map(id_to_path)
                        && ops::is_within(&main, &p.from)
                    {
                        let moved = format!("{}{}", p.to, &main[p.from.len()..]);
                        project.main = Some(path_to_id(&moved)?);
                        let root = project.root.display().to_string();
                        shared.store.lock().unwrap().set_main(&root, &moved);
                    }
                    ready(shared.files_changed(project))
                })
            }
            "fs.delete" => {
                let p: FsDelete = parse(params)?;
                self.with_project(|shared, project| {
                    ops::delete(&project.root, &p.path, p.permanent)?;
                    project.docs.retain(|&id, _| !ops::is_within(&id_to_path(id), &p.path));
                    ready(shared.files_changed(project))
                })
            }
            "fs.tree" => self.with_project(|_, project| {
                let root = project.root.clone();
                Ok(Box::new(move || Ok(json!(fs::tree(&root)))) as Deferred)
            }),
            "doc.open" => {
                let p: DocOpen = parse(params)?;
                self.with_project(|shared, project| ready(doc_open(shared, project, p)?))
            }
            "doc.change" => {
                let p: DocChange = parse(params)?;
                self.with_project(|shared, project| ready(doc_change(shared, project, p)?))
            }
            "doc.save" => {
                let p: DocSave = parse(params)?;
                self.with_project(|_, project| ready(doc_save(project, p)?))
            }
            "doc.close" => {
                let p: PathParam = parse(params)?;
                self.with_project(|shared, project| {
                    if project.docs.remove(&path_to_id(&p.path)?).is_some() {
                        shared.touch(project);
                    }
                    ready(Value::Null)
                })
            }
            "preview.pages" => {
                let p: PreviewPages = parse(params)?;
                self.with_project(|_, project| {
                    let compiled = project.compiled.clone();
                    Ok(Box::new(move || preview_pages(compiled, p)) as Deferred)
                })
            }
            "jump.fromClick" => {
                let p: JumpClick = parse(params)?;
                self.with_project(|_, project| {
                    let compiled = project.compiled.clone().filter(|c| c.revision == p.revision);
                    Ok(Box::new(move || {
                        let compiled =
                            compiled.ok_or_else(|| Error::new("stale", "anteprima superata"))?;
                        Ok(json!(jump::from_click(&compiled, p.page, p.x, p.y)))
                    }) as Deferred)
                })
            }
            "jump.fromCursor" => {
                let p: CursorAt = parse(params)?;
                self.with_project(|_, project| {
                    let compiled = project.compiled.clone();
                    Ok(Box::new(move || match compiled {
                        Some(c) => Ok(json!(jump::from_cursor(&c, &p.path, p.offset)?)),
                        None => Ok(json!([])),
                    }) as Deferred)
                })
            }
            "ide.complete" | "ide.tooltip" | "ide.signature" | "ide.definition" => {
                let p: IdeQuery = parse(params)?;
                let method = method.to_string();
                self.with_project(|shared, project| {
                    let id = path_to_id(&p.path)?;
                    let source = project
                        .docs
                        .get(&id)
                        .map(|doc| doc.source.clone())
                        .ok_or_else(|| Error::new("stale", "documento non aperto"))?;
                    let world = shared
                        .snapshot_of(project)
                        .ok_or_else(|| Error::new("no-main", "nessun file principale"))?;
                    let document = project.compiled.as_ref().map(|c| c.document.clone());
                    Ok(Box::new(move || {
                        let document = document.as_deref();
                        if method == "ide.signature" {
                            return Ok(json!(signature::signature(&world, &source, p.offset)));
                        }
                        Ok(match method.as_str() {
                            "ide.complete" => json!(complete::complete(
                                world, document, &source, p.offset, p.explicit
                            )),
                            "ide.tooltip" => {
                                json!(hover::hover(&world, document, &source, p.offset))
                            }
                            _ => {
                                json!(hover::goto_definition(&world, document, &source, p.offset))
                            }
                        })
                    }) as Deferred)
                })
            }
            "preview.refresh" => self.with_project(|shared, project| {
                shared.touch(project);
                ready(Value::Null)
            }),
            _ => Err(Error::not_found(format!("metodo sconosciuto: {method}"))),
        }
    }

    /// Carica un file nel progetto (dal pulsante o trascinato dal sistema).
    pub fn upload(&self, path: &str, data: &[u8], overwrite: bool) -> Result<()> {
        self.with_project(|shared, project| {
            ops::upload(&project.root, path, data, overwrite)?;
            shared.files_changed(project);
            Ok(())
        })
    }

    /// Contenuto grezzo di un file, per le anteprime di immagini e simili.
    pub fn read_file(&self, path: &str) -> Result<Vec<u8>> {
        let full = self.with_project(|shared, project| real_path(project, shared, path))?;
        Ok(std::fs::read(full)?)
    }

    /// Esporta lo stato attuale; restituisce nome del file proposto e dati.
    pub fn export(&self, format: &str, page: usize) -> Result<(String, Vec<u8>)> {
        let format_kind = Format::parse(format)?;
        let world = self.with_project(|shared, project| {
            shared
                .snapshot_of(project)
                .ok_or_else(|| Error::new("no-main", "nessun file principale"))
        })?;
        let stem = id_to_path(world.main);
        let stem = stem.rsplit('/').next().unwrap_or(&stem).trim_end_matches(".typ");
        let name = match format_kind {
            Format::Pdf => format!("{stem}.pdf"),
            _ => format!("{stem}-{}.{format}", page + 1),
        };
        Ok((name, export(&world, format_kind, page)?))
    }

    fn with_project<T>(&self, f: impl FnOnce(&Shared, &mut Project) -> Result<T>) -> Result<T> {
        let mut guard = self.shared.project.lock().unwrap();
        let project =
            guard.as_mut().ok_or_else(|| Error::new("no-project", "nessun progetto aperto"))?;
        f(&self.shared, project)
    }

    fn open_project(&self, p: OpenProject) -> Result<Value> {
        let root = PathBuf::from(&p.path).canonicalize()?;
        if !root.is_dir() {
            return Err(Error::invalid("non è una cartella"));
        }
        let key = root.display().to_string();
        let main = {
            let mut store = self.shared.store.lock().unwrap();
            store.opened(&key);
            store
                .main_of(&key)
                .filter(|m| fs::resolve(&root, m).is_ok_and(|p| p.is_file()))
                .map(str::to_string)
                .or_else(|| default_main(&root))
        };
        let fonts = Arc::new(self.shared.env.load_fonts(&root));
        let serial = {
            let mut serial = self.serial.lock().unwrap();
            *serial += 1;
            *serial
        };
        let mut project = Project {
            serial,
            root: Arc::new(root.clone()),
            main: main.as_deref().map(path_to_id).transpose()?,
            fonts,
            disk: Arc::default(),
            docs: HashMap::new(),
            revision: 0,
            compiled: None,
            _watcher: None,
        };
        let weak = Arc::downgrade(&self.shared);
        project._watcher = fs::watch::watch(&root, move |paths| {
            if let Some(shared) = weak.upgrade() {
                shared.external_changes(serial, &paths);
            }
        })
        // Senza watcher (es. limite di inotify) si lavora comunque.
        .inspect_err(|e| eprintln!("sincronizzazione col filesystem non disponibile: {e}"))
        .ok();
        self.shared.touch(&mut project);
        let info = project_info(&project);
        *self.shared.project.lock().unwrap() = Some(project);
        Ok(info)
    }
}

fn project_info(project: &Project) -> Value {
    json!({
        "root": project.root.display().to_string(),
        "main": project.main.map(id_to_path),
        "tree": fs::tree(&project.root),
    })
}

/// `main.typ` se esiste, altrimenti il primo file `.typ`.
fn default_main(root: &std::path::Path) -> Option<String> {
    let mut files: Vec<String> = fs::tree(root)
        .into_iter()
        .filter(|e| !e.dir && e.path.ends_with(".typ"))
        .map(|e| e.path)
        .collect();
    files.sort_by_key(|p| (p != "main.typ", p.matches('/').count(), p.clone()));
    files.into_iter().next()
}

fn parse<T: DeserializeOwned>(params: Value) -> Result<T> {
    serde_json::from_value(params).map_err(|e| Error::invalid(e.to_string()))
}

fn ready(value: Value) -> Result<Deferred> {
    Ok(Box::new(move || Ok(value)))
}

#[derive(Deserialize)]
struct OpenProject {
    path: String,
}

#[derive(Deserialize)]
struct CreateProject {
    parent: String,
    name: String,
}

#[derive(Deserialize)]
struct Browse {
    path: Option<String>,
}

#[derive(Deserialize)]
struct FsCreate {
    path: String,
    #[serde(default)]
    dir: bool,
}

#[derive(Deserialize)]
struct FsRename {
    from: String,
    to: String,
}

#[derive(Deserialize)]
struct FsDelete {
    path: String,
    #[serde(default)]
    permanent: bool,
}

#[derive(Deserialize)]
struct PathParam {
    path: String,
}

#[derive(Deserialize)]
struct DocOpen {
    path: String,
    /// Dopo una riconnessione il frontend ripristina così il proprio buffer.
    text: Option<String>,
}

#[derive(Deserialize)]
struct DocChange {
    path: String,
    /// Versione risultante; deve essere la successiva a quella nota.
    version: u64,
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct DocSave {
    path: String,
    /// Sovrascrive anche se il file è cambiato su disco.
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
struct PreviewPages {
    revision: u64,
    indices: Vec<usize>,
}

#[derive(Deserialize)]
struct JumpClick {
    revision: u64,
    page: usize,
    x: f64,
    y: f64,
}

#[derive(Deserialize)]
struct CursorAt {
    path: String,
    offset: usize,
}

#[derive(Deserialize)]
struct IdeQuery {
    path: String,
    offset: usize,
    /// Completamento richiesto esplicitamente (Ctrl+Spazio).
    #[serde(default)]
    explicit: bool,
}

fn real_path(project: &Project, shared: &Shared, path: &str) -> Result<PathBuf> {
    if path.starts_with('@') {
        let id = path_to_id(path)?;
        let VirtualRoot::Package(spec) = id.root() else {
            return Err(Error::invalid("pacchetto non valido"));
        };
        let root = shared.env.packages.obtain(spec).map_err(|e| Error::not_found(e.to_string()))?;
        root.resolve(id.vpath()).map_err(|e| Error::not_found(e.to_string()))
    } else {
        fs::resolve(&project.root, path)
    }
}

fn read_text(path: &std::path::Path) -> Result<String> {
    String::from_utf8(std::fs::read(path)?)
        .map_err(|_| Error::new("binary", "il file non è un testo UTF-8"))
}

fn doc_open(shared: &Shared, project: &mut Project, p: DocOpen) -> Result<Value> {
    let id = path_to_id(&p.path)?;
    let readonly = p.path.starts_with('@');
    if !project.docs.contains_key(&id) {
        let saved = read_text(&real_path(project, shared, &p.path)?)?;
        let source = Source::new(id, saved.clone());
        project.docs.insert(id, Document { source, saved, version: 0 });
    }
    let doc = project.docs.get_mut(&id).expect("appena inserito");
    let mut restored = false;
    if let Some(text) = p.text.filter(|t| !readonly && t != doc.source.text()) {
        doc.source.replace(&text);
        restored = true;
    }
    let result = json!({
        "text": doc.source.text(),
        "saved": doc.saved,
        "version": doc.version,
        "readonly": readonly,
    });
    if restored {
        shared.touch(project);
    }
    Ok(result)
}

fn doc_change(shared: &Shared, project: &mut Project, p: DocChange) -> Result<Value> {
    let id = path_to_id(&p.path)?;
    if p.path.starts_with('@') {
        return Err(Error::invalid("i file dei pacchetti sono in sola lettura"));
    }
    let doc =
        project.docs.get_mut(&id).ok_or_else(|| Error::new("stale", "documento non aperto"))?;
    if p.version != doc.version + 1 {
        return Err(Error::new("stale", "versione del documento non allineata"));
    }
    for change in p.changes {
        let from = utf16_to_byte(&doc.source, change.from);
        let to = utf16_to_byte(&doc.source, change.to).max(from);
        doc.source.edit(from..to, &change.insert);
    }
    doc.version = p.version;
    shared.touch(project);
    Ok(Value::Null)
}

fn doc_save(project: &mut Project, p: DocSave) -> Result<Value> {
    let id = path_to_id(&p.path)?;
    if p.path.starts_with('@') {
        return Err(Error::invalid("i file dei pacchetti sono in sola lettura"));
    }
    let path = fs::resolve(&project.root, &p.path)?;
    let doc =
        project.docs.get_mut(&id).ok_or_else(|| Error::new("stale", "documento non aperto"))?;
    if !p.force {
        match std::fs::read(&path) {
            Ok(disk) if disk != doc.saved.as_bytes() && disk != doc.source.text().as_bytes() => {
                return Err(Error::new("conflict", "il file è stato modificato su disco"));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::new("conflict", "il file è stato eliminato da disco"));
            }
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
    }
    fs::write_atomic(&path, doc.source.text().as_bytes())?;
    doc.saved = doc.source.text().to_string();
    // La cache va rinnovata: conterrebbe il vecchio contenuto se il file viene
    // chiuso.
    project.disk = Arc::default();
    Ok(json!({ "version": doc.version }))
}

fn preview_pages(compiled: Option<Compiled>, p: PreviewPages) -> Result<Value> {
    let compiled = compiled
        .filter(|c| c.revision == p.revision)
        .ok_or_else(|| Error::new("stale", "anteprima superata"))?;
    let options = typst_svg::SvgOptions::default();
    let pages: Vec<Value> = p
        .indices
        .iter()
        .filter_map(|&index| {
            let page = compiled.document.pages().get(index)?;
            Some(json!({
                "index": index,
                "hash": compiled.hashes[index],
                "svg": typst_svg::svg(page, &options),
            }))
        })
        .collect();
    Ok(json!(pages))
}
