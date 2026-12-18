//! Aiuto firma: i parametri della funzione di cui si stanno scrivendo gli
//! argomenti.

use serde::Serialize;
use typst::foundations::{Func, ParamInfo, Repr, Value};
use typst::syntax::{LinkedNode, Side, Source, SyntaxKind};
use typst_ide::analyze_expr;

use super::docs::summary;
use crate::text::utf16_to_byte;
use crate::world::Snapshot;

#[derive(Debug, Serialize)]
pub struct Param {
    pub label: String,
    pub docs: String,
}

#[derive(Debug, Serialize)]
pub struct Signature {
    pub name: String,
    pub params: Vec<Param>,
    /// Indice del parametro in corso di scrittura.
    pub active: Option<usize>,
}

/// Gli argomenti che racchiudono il cursore e l'espressione chiamata.
fn call_at<'a>(
    root: &'a LinkedNode<'a>,
    cursor: usize,
) -> Option<(LinkedNode<'a>, LinkedNode<'a>)> {
    let mut node = root.leaf_at(cursor, Side::Before)?;
    loop {
        if node.kind() == SyntaxKind::Args {
            let inside = node
                .children()
                .any(|c| c.kind() == SyntaxKind::LeftParen && cursor >= c.range().end)
                && !node
                    .children()
                    .any(|c| c.kind() == SyntaxKind::RightParen && cursor > c.offset());
            let parent = node.parent()?;
            if inside {
                // `f(..)` oppure `set f(..)`: la funzione precede gli argomenti.
                let callee = node.prev_sibling()?;
                if matches!(
                    parent.kind(),
                    SyntaxKind::FuncCall | SyntaxKind::SetRule | SyntaxKind::MathCall
                ) {
                    return Some((node.clone(), callee));
                }
            }
        }
        node = node.parent()?.clone();
    }
}

fn describe(param: &ParamInfo) -> Option<Param> {
    let name = param.name().unwrap_or("…");
    let mut label = if param.variadic() { format!("..{name}") } else { name.to_string() };
    if let Some(default) = param.default() {
        let repr = default.repr();
        // I valori predefiniti molto lunghi renderebbero illeggibile la firma.
        let short = if repr.chars().count() > 24 { "…" } else { repr.as_str() };
        label = format!("{label}: {short}");
    } else if !param.positional() {
        label.push(':');
    }
    let docs = param.to_native().map(|n| summary(n.docs)).unwrap_or_default();
    Some(Param { label, docs })
}

/// Indice del parametro corrispondente alla posizione del cursore.
fn active_param(args: &LinkedNode, params: &[ParamInfo], cursor: usize) -> Option<usize> {
    let mut positional = 0;
    let mut current: Option<LinkedNode> = None;
    for child in args.children() {
        if child.offset() >= cursor {
            break;
        }
        match child.kind() {
            SyntaxKind::Comma => {
                if current.take().is_some_and(|c| c.kind() != SyntaxKind::Named) {
                    positional += 1;
                }
            }
            SyntaxKind::LeftParen | SyntaxKind::Space | SyntaxKind::Parbreak => {}
            _ => current = Some(child),
        }
    }
    if let Some(named) = current.filter(|c| c.kind() == SyntaxKind::Named) {
        let name = named.children().next()?.leaf_text().clone();
        return params.iter().position(|p| p.name() == Some(name.as_str()));
    }
    let mut seen = 0;
    for (i, param) in params.iter().enumerate() {
        if !param.positional() {
            continue;
        }
        if seen == positional || param.variadic() {
            return Some(i);
        }
        seen += 1;
    }
    None
}

pub fn signature(world: &Snapshot, source: &Source, offset: usize) -> Option<Signature> {
    let cursor = utf16_to_byte(source, offset);
    let root = LinkedNode::new(source.root());
    let (args, callee) = call_at(&root, cursor)?;
    let func: Func = match analyze_expr(world, &callee).into_iter().next()?.0 {
        Value::Func(func) => func,
        Value::Type(ty) => ty.constructor().ok()?,
        _ => return None,
    };
    let mut params: Vec<ParamInfo> = func.params().collect();
    // In `valore.metodo(..)` il ricevente non va riscritto.
    if callee.kind() == SyntaxKind::FieldAccess
        && params.first().is_some_and(|p| p.name() == Some("self"))
    {
        params.remove(0);
    }
    let active = active_param(&args, &params, cursor);
    Some(Signature {
        name: func.name().map(str::to_string).unwrap_or_else(|| "funzione".into()),
        params: params.iter().filter_map(describe).collect(),
        active,
    })
}
