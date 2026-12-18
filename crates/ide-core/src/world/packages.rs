//! Elenco dei pacchetti, per completare `#import "@…"`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use typst::ecow::EcoString;
use typst::syntax::package::PackageSpec;
use typst_kit::downloader::{Downloader, SystemDownloader};
use typst_kit::packages::{FsPackages, SystemPackages};

const INDEX_URL: &str = "https://packages.typst.org/preview/index.json";

pub type PackageList = Arc<Vec<(PackageSpec, Option<EcoString>)>>;

#[derive(Deserialize)]
struct IndexEntry {
    name: String,
    version: String,
    description: Option<String>,
}

#[derive(Default)]
pub struct Catalog {
    /// Indice online, scaricato al più una volta per sessione.
    online: Mutex<Option<Arc<Vec<(PackageSpec, Option<EcoString>)>>>>,
}

impl Catalog {
    /// Pacchetti installati o in cache più, se raggiungibile, l'indice online.
    pub fn list(&self, system: &SystemPackages, downloader: &SystemDownloader) -> PackageList {
        let mut all = BTreeMap::new();
        let mut online = self.online.lock().unwrap();
        if online.is_none() {
            *online = fetch(downloader).map(Arc::new);
        }
        for (spec, description) in online.iter().flat_map(|list| list.iter()) {
            all.insert(spec.to_string(), (spec.clone(), description.clone()));
        }
        for dir in [system.data(), system.cache()].into_iter().flatten() {
            for spec in scan(dir) {
                all.entry(spec.to_string()).or_insert((spec, None));
            }
        }
        Arc::new(all.into_values().collect())
    }
}

fn fetch(downloader: &SystemDownloader) -> Option<Vec<(PackageSpec, Option<EcoString>)>> {
    let data = downloader.download(&"index", INDEX_URL).ok()?;
    let entries: Vec<IndexEntry> = serde_json::from_slice(&data).ok()?;
    Some(
        entries
            .into_iter()
            .filter_map(|e| {
                let spec = format!("@preview/{}:{}", e.name, e.version).parse().ok()?;
                Some((spec, e.description.map(EcoString::from)))
            })
            .collect(),
    )
}

/// Struttura `<namespace>/<nome>/<versione>/`.
fn scan(dir: &FsPackages) -> Vec<PackageSpec> {
    let children = |path: &std::path::Path| -> Vec<(String, std::path::PathBuf)> {
        std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
            .collect()
    };
    let mut out = Vec::new();
    for (namespace, path) in children(dir.path()) {
        for (name, path) in children(&path) {
            for (version, _) in children(&path) {
                out.extend(format!("@{namespace}/{name}:{version}").parse::<PackageSpec>().ok());
            }
        }
    }
    out
}
