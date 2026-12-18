//! Autocompletamento.

use std::collections::BTreeSet;

use serde::Serialize;
use typst::syntax::{LinkedNode, Side, Source, SyntaxKind};
use typst_ide::{CompletionKind, autocomplete};
use typst_layout::PagedDocument;

use crate::text::{byte_to_utf16, utf16_to_byte};
use crate::world::Snapshot;

#[derive(Debug, Serialize)]
pub struct Item {
    /// `func`, `param`, `path`, `dir`, `symbol`…
    pub kind: String,
    pub label: String,
    /// Snippet con segnaposto `${…}`; assente se coincide con `label`.
    pub apply: Option<String>,
    pub detail: Option<String>,
    pub symbol: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Completions {
    /// Offset UTF-16 da cui sostituire.
    pub from: usize,
    pub options: Vec<Item>,
}

pub fn complete(
    mut world: Snapshot,
    document: Option<&PagedDocument>,
    source: &Source,
    offset: usize,
    explicit: bool,
) -> Option<Completions> {
    let cursor = utf16_to_byte(source, offset);
    if wants_packages(source, cursor) {
        let env = world.env.clone();
        world.package_list = env.catalog.list(&env.packages, &env.downloader);
    }

    let (from, found) = read_paths(&world, source, cursor)
        .or_else(|| autocomplete(&world, document, source, cursor, explicit))?;

    let mut options: Vec<Item> = found
        .into_iter()
        .map(|c| {
            let (kind, symbol) = match c.kind {
                CompletionKind::Symbol(s) => ("symbol".to_string(), Some(s.to_string())),
                other => {
                    let name = serde_json::to_value(&other).ok();
                    (name.and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(), None)
                }
            };
            Item {
                kind,
                label: c.label.to_string(),
                apply: c.apply.map(|a| a.to_string()),
                detail: c.detail.map(|d| d.to_string()),
                symbol,
            }
        })
        .collect();
    add_folders(&mut options);
    Some(Completions { from: byte_to_utf16(source, from), options })
}

fn wants_packages(source: &Source, cursor: usize) -> bool {
    let before = &source.text()[..cursor];
    let line = before.rsplit('\n').next().unwrap_or_default();
    line.contains("import") && line.rsplit('"').next().is_some_and(|s| s.starts_with('@'))
}

/// `typst-ide` non propone percorsi per `read("…")`.
fn read_paths(
    world: &Snapshot,
    source: &Source,
    cursor: usize,
) -> Option<(usize, Vec<typst_ide::Completion>)> {
    let leaf = LinkedNode::new(source.root()).leaf_at(cursor, Side::Before)?;
    if leaf.kind() != SyntaxKind::Str {
        return None;
    }
    let args = leaf.parent().filter(|p| p.kind() == SyntaxKind::Args)?;
    let callee = args.prev_sibling()?;
    let first = args.children().find(|c| c.kind() == SyntaxKind::Str)?;
    if callee.leaf_text() != "read" || first.offset() != leaf.offset() {
        return None;
    }
    let current = source.id().vpath().parent()?;
    let options = typst_ide::IdeWorld::files(world)
        .into_iter()
        .filter(|&id| id != source.id())
        .map(|id| typst_ide::Completion {
            kind: CompletionKind::Path,
            label: format!("\"{}\"", id.vpath().relative_from(&current)).into(),
            apply: None,
            detail: None,
        })
        .collect();
    Some((leaf.offset(), options))
}

/// Accanto ai file propone le cartelle che li contengono, per navigarle.
fn add_folders(options: &mut Vec<Item>) {
    let folders: BTreeSet<String> = options
        .iter()
        .filter(|o| o.kind == "path")
        .flat_map(|o| {
            let path = o.label.trim_start_matches('"');
            path.match_indices('/')
                .map(|(i, _)| &path[..=i])
                .filter(|dir| !dir.ends_with("../"))
                .map(|dir| format!("\"{dir}"))
                .collect::<Vec<_>>()
        })
        .collect();
    options.extend(folders.into_iter().map(|label| Item {
        kind: "dir".into(),
        label,
        apply: None,
        detail: None,
        symbol: None,
    }));
}
