//! Da `SourceDiagnostic` a posizioni che l'editor capisce.

use std::ops::Range;

use serde::Serialize;
use typst::diag::{Severity, SourceDiagnostic};
use typst::syntax::{DiagSpan, FileId, Source};
use typst::{World, WorldExt};

use crate::text::{byte_to_utf16, line_column};
use crate::world::{Snapshot, id_to_path};

#[derive(Debug, Clone, Serialize)]
pub struct Location {
    pub path: String,
    /// Offset in unità UTF-16.
    pub from: usize,
    pub to: usize,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub severity: &'static str,
    pub message: String,
    pub hints: Vec<String>,
    /// Assente per gli errori non legati a un file.
    pub location: Option<Location>,
}

/// La sorgente di un file, anche se non è un file `.typ` (es. un `.yaml`
/// della bibliografia).
fn source_of(world: &Snapshot, id: FileId) -> Option<Source> {
    world.source(id).ok()
}

fn locate(world: &Snapshot, span: DiagSpan) -> Option<Location> {
    let id = span.id()?;
    let range: Range<usize> = world.range(span)?;
    let source = source_of(world, id)?;
    let (line, column) = line_column(&source, range.start);
    Some(Location {
        path: id_to_path(id),
        from: byte_to_utf16(&source, range.start),
        to: byte_to_utf16(&source, range.end),
        line,
        column,
    })
}

pub fn convert(world: &Snapshot, diagnostics: &[SourceDiagnostic]) -> Vec<Diagnostic> {
    diagnostics
        .iter()
        .map(|d| {
            let mut hints: Vec<String> = d.hints.iter().map(|h| h.v.to_string()).collect();
            let mut location = locate(world, d.span);
            // Se l'errore nasce in un pacchetto (o in nessun file), si indica il
            // punto del progetto che ha portato lì.
            if location.as_ref().is_none_or(|l| l.path.starts_with('@'))
                && let Some((point, outer)) = d.trace.iter().find_map(|point| {
                    let location = locate(world, point.span.into())?;
                    (!location.path.starts_with('@')).then_some((point, location))
                })
            {
                if let Some(inner) = &location {
                    hints.push(format!("l'errore nasce in {}:{}", inner.path, inner.line));
                }
                hints.push(point.v.to_string());
                location = Some(outer);
            }
            Diagnostic {
                severity: match d.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                },
                message: d.message.to_string(),
                hints,
                location,
            }
        })
        .collect()
}
