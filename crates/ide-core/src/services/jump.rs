//! Salto tra anteprima e sorgente.

use std::num::NonZeroUsize;

use serde::Serialize;
use typst::World;
use typst::introspection::PagedPosition;
use typst::layout::{Abs, Point};
use typst::syntax::{LinkedNode, Source, SyntaxKind};
use typst_ide::{Jump, jump_from_click, jump_from_cursor};

use crate::compile::Compiled;
use crate::protocol::Result;
use crate::text::{byte_to_utf16, utf16_to_byte};
use crate::world::{id_to_path, path_to_id};

/// Coordinate in punti tipografici dall'angolo in alto a sinistra della pagina.
#[derive(Debug, Serialize)]
pub struct PagePoint {
    /// Indice da 0.
    pub page: usize,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    File { path: String, offset: usize },
    Url { url: String },
    Position(PagePoint),
}

fn page_point(position: PagedPosition) -> PagePoint {
    PagePoint {
        page: position.page.get() - 1,
        x: position.point.x.to_pt(),
        y: position.point.y.to_pt(),
    }
}

pub fn from_click(compiled: &Compiled, page: usize, x: f64, y: f64) -> Option<Target> {
    let position = PagedPosition {
        page: NonZeroUsize::new(page + 1)?,
        point: Point::new(Abs::pt(x), Abs::pt(y)),
    };
    Some(match jump_from_click(&compiled.world, compiled.document.as_ref(), &position)? {
        Jump::File(id, byte) => {
            let source = compiled.world.source(id).ok()?;
            Target::File { path: id_to_path(id), offset: byte_to_utf16(&source, byte) }
        }
        Jump::Url(url) => Target::Url { url: url.to_string() },
        Jump::Position(position) => Target::Position(page_point(position)),
    })
}

/// Posizione di testo più vicina a `cursor` sulla stessa riga: così il comando
/// funziona anche con il cursore su `=`, `*` o a fine riga.
fn text_near(source: &Source, cursor: usize) -> Option<usize> {
    let lines = source.lines();
    let range = lines.line_to_range(lines.byte_to_line(cursor)?)?;
    let root = LinkedNode::new(source.root());
    let mut best: Option<(usize, usize)> = None;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let span = node.range();
        if span.end <= range.start || span.start >= range.end {
            continue;
        }
        if matches!(node.kind(), SyntaxKind::Text | SyntaxKind::MathText) {
            let inside = cursor.clamp(span.start + 1, span.end.max(span.start + 1));
            let distance = cursor.abs_diff(inside);
            if best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, inside));
            }
        }
        stack.extend(node.children());
    }
    best.map(|(_, byte)| byte)
}

pub fn from_cursor(compiled: &Compiled, path: &str, offset: usize) -> Result<Vec<PagePoint>> {
    let id = path_to_id(path)?;
    let Ok(source) = compiled.world.source(id) else { return Ok(Vec::new()) };
    let cursor = utf16_to_byte(&source, offset);
    let Some(cursor) = text_near(&source, cursor) else { return Ok(Vec::new()) };
    Ok(jump_from_cursor(compiled.document.as_ref(), &source, cursor)
        .into_iter()
        .map(page_point)
        .collect())
}
