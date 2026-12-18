//! Tooltip al passaggio del mouse e "vai alla definizione".

use serde::Serialize;
use typst::foundations::Value;
use typst::syntax::{LinkedNode, Side, Source, SyntaxKind, ast};
use typst::{World, WorldExt};
use typst_ide::{Definition, Tooltip, analyze_expr, definition, tooltip};
use typst_layout::PagedDocument;

use super::docs::summary;
use crate::text::{byte_to_utf16, utf16_to_byte};
use crate::world::{Snapshot, id_to_path};

#[derive(Debug, Default, Serialize)]
pub struct Hover {
    pub text: Option<String>,
    pub code: Option<String>,
    pub docs: Option<String>,
    /// Percorso di un'immagine del progetto da mostrare in anteprima.
    pub image: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Place {
    pub path: String,
    pub offset: usize,
}

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "svg", "webp"];

fn image_under(world: &Snapshot, source: &Source, cursor: usize) -> Option<String> {
    let leaf = LinkedNode::new(source.root()).leaf_at(cursor, Side::After)?;
    let value = leaf.cast::<ast::Str>()?.get();
    let extension = value.rsplit('.').next()?.to_lowercase();
    if !IMAGES.contains(&extension.as_str()) {
        return None;
    }
    let id = source.id();
    let vpath = match value.strip_prefix('/') {
        Some(rooted) => typst::syntax::VirtualPath::new(rooted).ok()?,
        None => id.vpath().parent()?.join(&value).ok()?,
    };
    let target = typst::syntax::RootedPath::new(id.get().root().clone(), vpath).intern();
    world.file(target).ok()?;
    Some(id_to_path(target))
}

fn function_docs(world: &Snapshot, source: &Source, cursor: usize) -> Option<String> {
    let root = LinkedNode::new(source.root());
    let leaf = root.leaf_at(cursor, Side::After)?;
    if !matches!(leaf.kind(), SyntaxKind::Ident | SyntaxKind::MathIdent) {
        return None;
    }
    // In `a.b` la funzione è l'intero accesso, non il solo campo.
    let target = match leaf.parent() {
        Some(p) if p.kind() == SyntaxKind::FieldAccess && leaf.prev_sibling().is_some() => p,
        _ => &leaf,
    };
    match analyze_expr(world, target).into_iter().next()?.0 {
        Value::Func(func) => func.docs().map(summary),
        _ => None,
    }
}

pub fn hover(
    world: &Snapshot,
    document: Option<&PagedDocument>,
    source: &Source,
    offset: usize,
) -> Option<Hover> {
    let cursor = utf16_to_byte(source, offset);
    let mut hover = Hover {
        image: image_under(world, source, cursor),
        docs: function_docs(world, source, cursor),
        ..Hover::default()
    };
    match tooltip(world, document, source, cursor, Side::After) {
        Some(Tooltip::Text(text)) => hover.text = Some(text.to_string()),
        Some(Tooltip::Code(code)) => hover.code = Some(code.to_string()),
        None => {}
    }
    let empty = hover.image.is_none()
        && hover.docs.is_none()
        && hover.text.is_none()
        && hover.code.is_none();
    (!empty).then_some(hover)
}

pub fn goto_definition(
    world: &Snapshot,
    document: Option<&PagedDocument>,
    source: &Source,
    offset: usize,
) -> Option<Place> {
    let cursor = utf16_to_byte(source, offset);
    let found = [Side::After, Side::Before]
        .into_iter()
        .find_map(|side| definition(world, document, source, cursor, side))?;
    match found {
        Definition::Span(span) => {
            let id = span.id()?;
            let start = world.range(span)?.start;
            let target = world.source(id).ok()?;
            Some(Place { path: id_to_path(id), offset: byte_to_utf16(&target, start) })
        }
        Definition::File(id) => Some(Place { path: id_to_path(id), offset: 0 }),
        Definition::Std(_) => None,
    }
}
