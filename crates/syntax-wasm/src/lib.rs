//! Analisi sintattica nel browser con il parser ufficiale di Typst. Tutti gli
//! offset sono in unità UTF-16, come in CodeMirror.

use std::ops::Range;

use typst_syntax::{
    LinkedNode, Side, Source, SyntaxKind, SyntaxMode, Tag, highlight,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct SyntaxDoc {
    source: Source,
}

#[wasm_bindgen]
impl SyntaxDoc {
    #[wasm_bindgen(constructor)]
    pub fn new(text: String) -> SyntaxDoc {
        SyntaxDoc { source: Source::detached(text) }
    }

    /// Modifica incrementale: sostituisce `from..to` con `insert`.
    pub fn edit(&mut self, from: usize, to: usize, insert: &str) {
        let (from, to) = (self.byte(from), self.byte(to));
        self.source.edit(from..to.max(from), insert);
    }

    /// Triple `[inizio, fine, tag]` per i nodi che intersecano l'intervallo.
    /// I tag annidati seguono quelli che li contengono.
    pub fn highlights(&self, from: usize, to: usize) -> Vec<u32> {
        let range = self.byte(from)..self.byte(to);
        let mut out = Vec::new();
        self.walk(&LinkedNode::new(self.source.root()), &range, &mut out);
        out
    }

    /// Contesto nel punto: `markup`, `code`, `math`, `string`, `comment`, `raw`.
    pub fn context(&self, pos: usize) -> String {
        let pos = self.byte(pos);
        let root = LinkedNode::new(self.source.root());
        let Some(leaf) = root.leaf_at(pos, Side::Before) else { return "markup".into() };
        let inside = |node: &LinkedNode| {
            let range = node.range();
            pos > range.start && pos < range.end
        };
        match leaf.kind() {
            // Un commento di riga continua fino a fine riga.
            SyntaxKind::LineComment => return "comment".into(),
            SyntaxKind::BlockComment if inside(&leaf) => return "comment".into(),
            SyntaxKind::Str if inside(&leaf) => return "string".into(),
            _ => {}
        }
        let mut node = Some(&leaf);
        while let Some(n) = node {
            if n.kind() == SyntaxKind::Raw && inside(n) {
                return "raw".into();
            }
            node = n.parent();
        }
        match leaf.mode_after() {
            Some(SyntaxMode::Code) => "code",
            Some(SyntaxMode::Math) => "math",
            _ => "markup",
        }
        .into()
    }

    /// Livello di rientro per una riga che inizia in `pos`: numero di righe che
    /// hanno aperto un delimitatore non ancora chiuso.
    pub fn indent_level(&self, pos: usize) -> usize {
        let pos = self.byte(pos);
        let mut lines = Vec::new();
        self.open_lines(&LinkedNode::new(self.source.root()), pos, &mut lines);
        lines.dedup();
        lines.len()
    }
}

impl SyntaxDoc {
    fn byte(&self, utf16: usize) -> usize {
        let lines = self.source.lines();
        lines.utf16_to_byte(utf16.min(lines.len_utf16())).unwrap_or(lines.len_bytes())
    }

    fn utf16(&self, byte: usize) -> u32 {
        self.source.lines().byte_to_utf16(byte).unwrap_or_default() as u32
    }

    fn walk(&self, node: &LinkedNode, range: &Range<usize>, out: &mut Vec<u32>) {
        let span = node.range();
        if span.end < range.start || span.start > range.end {
            return;
        }
        if let Some(tag) = highlight(node)
            && !span.is_empty()
        {
            out.extend([self.utf16(span.start), self.utf16(span.end), tag_index(tag)]);
        }
        for child in node.children() {
            self.walk(&child, range, out);
        }
    }

    fn open_lines(&self, node: &LinkedNode, pos: usize, lines: &mut Vec<usize>) {
        let range = node.range();
        if range.start >= pos {
            return;
        }
        let delimited = matches!(
            node.kind(),
            SyntaxKind::CodeBlock
                | SyntaxKind::ContentBlock
                | SyntaxKind::Args
                | SyntaxKind::Array
                | SyntaxKind::Dict
                | SyntaxKind::Params
                | SyntaxKind::Parenthesized
                | SyntaxKind::Destructuring
                | SyntaxKind::Equation
        );
        if delimited {
            // `#f()[..]` ha argomenti senza parentesi proprie: conta solo chi
            // ha davvero un'apertura e non ancora la chiusura prima di `pos`.
            let mut closer = None;
            let mut closed = false;
            for child in node.children() {
                match closer {
                    None => {
                        closer = match child.kind() {
                            SyntaxKind::LeftBrace => Some(SyntaxKind::RightBrace),
                            SyntaxKind::LeftBracket => Some(SyntaxKind::RightBracket),
                            SyntaxKind::LeftParen => Some(SyntaxKind::RightParen),
                            SyntaxKind::Dollar => Some(SyntaxKind::Dollar),
                            _ => None,
                        }
                    }
                    Some(kind) => closed |= child.kind() == kind && child.offset() < pos,
                }
            }
            if closer.is_some() && !closed {
                lines.push(self.source.lines().byte_to_line(range.start).unwrap_or(0));
            }
        }
        for child in node.children() {
            self.open_lines(&child, pos, lines);
        }
    }
}

/// L'ordine deve corrispondere a `TAGS` in `frontend/src/editor/typst.ts`.
fn tag_index(tag: Tag) -> u32 {
    match tag {
        Tag::Comment => 0,
        Tag::Punctuation => 1,
        Tag::Escape => 2,
        Tag::Strong => 3,
        Tag::Emph => 4,
        Tag::Link => 5,
        Tag::Raw => 6,
        Tag::Label => 7,
        Tag::Ref => 8,
        Tag::Heading => 9,
        Tag::ListMarker => 10,
        Tag::ListTerm => 11,
        Tag::MathDelimiter => 12,
        Tag::MathOperator => 13,
        Tag::MathGroupingParens => 14,
        Tag::Keyword => 15,
        Tag::Operator => 16,
        Tag::Number => 17,
        Tag::String => 18,
        Tag::Function => 19,
        Tag::Interpolated => 20,
        Tag::Error => 21,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_follows_typst_modes() {
        let doc = SyntaxDoc::new("a #let x = 1\n$ y $ \"q\" // c\n`r` #f(\"s\")".into());
        let at = |needle: &str| {
            let byte = doc.source.text().find(needle).unwrap() + 1;
            doc.context(byte)
        };
        assert_eq!(at("a "), "markup");
        assert_eq!(at("x ="), "code");
        assert_eq!(at(" y"), "math");
        assert_eq!(at("// c"), "comment");
        assert_eq!(at("r`"), "raw");
        assert_eq!(at("s\")"), "string");
    }

    #[test]
    fn indent_counts_lines_with_open_delimiters() {
        let doc = SyntaxDoc::new("#f(a, {\n  [\nx\n  ]\n})\n".into());
        let line = |n: usize| doc.indent_level(doc.source.lines().line_to_byte(n).unwrap());
        assert_eq!((line(0), line(1), line(2), line(5)), (0, 1, 2, 0));
    }

    #[test]
    fn trailing_content_arguments_do_not_indent() {
        let text = "#link(\"a\")[b]\n#f[mondo]\n$ n(n+1) $\n";
        let doc = SyntaxDoc::new(text.into());
        assert_eq!(doc.indent_level(text.len()), 0);
    }
}
