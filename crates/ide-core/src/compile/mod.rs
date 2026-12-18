//! Thread di compilazione: compila sempre la revisione più recente e pubblica
//! pagine e diagnostiche.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub mod diagnostics;

use serde::Serialize;
use serde_json::json;
use typst_layout::PagedDocument;

use crate::engine::Shared;
use crate::world::Snapshot;

/// Attesa dopo l'ultima modifica prima di compilare.
const DEBOUNCE: Duration = Duration::from_millis(180);
/// Con modifiche continue si compila comunque dopo questo intervallo.
const MAX_DELAY: Duration = Duration::from_millis(900);

/// L'ultima compilazione riuscita, con la snapshot che l'ha prodotta (serve a
/// risolvere gli span in modo coerente).
#[derive(Clone)]
pub struct Compiled {
    pub document: Arc<PagedDocument>,
    pub world: Snapshot,
    pub revision: u64,
    pub hashes: Arc<Vec<String>>,
}

#[derive(Serialize)]
struct PageInfo<'a> {
    hash: &'a str,
    width: f64,
    height: f64,
}

pub(crate) fn run(shared: Weak<Shared>, dirty: Receiver<()>) {
    while dirty.recv().is_ok() {
        let start = Instant::now();
        while start.elapsed() < MAX_DELAY {
            match dirty.recv_timeout(DEBOUNCE) {
                Ok(()) => continue,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let Some(shared) = shared.upgrade() else { return };
        // Un panic del compilatore non deve fermare l'anteprima per sempre.
        if catch_unwind(AssertUnwindSafe(|| compile_once(&shared))).is_err() {
            shared.emit("compile.status", json!({ "state": "error", "millis": 0 }));
        }
        // Libera la memoizzazione non usata nelle ultime compilazioni.
        comemo::evict(10);
    }
}

fn compile_once(shared: &Shared) {
    let Some((snapshot, revision, project)) = shared.compile_input() else { return };
    shared.emit("compile.status", json!({ "state": "compiling", "revision": revision }));

    let start = Instant::now();
    let warned = typst::compile::<PagedDocument>(&snapshot);
    let millis = start.elapsed().as_millis() as u64;

    // Nel frattempo può essere stato aperto un altro progetto.
    if !shared.is_current_project(project) {
        return;
    }

    let ok = warned.output.is_ok();
    let mut messages = diagnostics::convert(&snapshot, &warned.warnings);
    let versions = shared.document_versions(&snapshot);
    match warned.output {
        Ok(document) => {
            let hashes: Vec<String> = document
                .pages()
                .iter()
                .map(|page| format!("{:032x}", typst::utils::hash128(page)))
                .collect();
            let pages: Vec<PageInfo> = document
                .pages()
                .iter()
                .zip(&hashes)
                .map(|(page, hash)| PageInfo {
                    hash,
                    width: page.frame.width().to_pt(),
                    height: page.frame.height().to_pt(),
                })
                .collect();
            let data = json!({ "revision": revision, "pages": pages });
            shared.store_compiled(Compiled {
                document: Arc::new(document),
                world: snapshot,
                revision,
                hashes: Arc::new(hashes),
            });
            shared.emit("compile.result", data);
        }
        // L'ultima anteprima valida resta visibile.
        Err(errors) => {
            messages.splice(0..0, diagnostics::convert(&snapshot, &errors));
        }
    }
    shared.emit(
        "diagnostics",
        json!({ "revision": revision, "versions": versions, "items": messages }),
    );

    let state = if ok { "ok" } else { "error" };
    shared
        .emit("compile.status", json!({ "state": state, "revision": revision, "millis": millis }));
}
