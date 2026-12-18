//! Conversioni tra offset in byte (Typst) e in unità UTF-16 (CodeMirror).

use typst_syntax::Source;

/// Offset UTF-16 → byte. Valori oltre la fine vengono riportati alla fine; un
/// offset nel mezzo di una coppia surrogata avanza al carattere successivo.
pub fn utf16_to_byte(source: &Source, utf16: usize) -> usize {
    let lines = source.lines();
    lines.utf16_to_byte(utf16.min(lines.len_utf16())).unwrap_or(lines.len_bytes())
}

/// Offset in byte → UTF-16. Accetta anche offset non allineati a un carattere.
pub fn byte_to_utf16(source: &Source, byte: usize) -> usize {
    let text = source.text();
    let mut byte = byte.min(text.len());
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    source.lines().byte_to_utf16(byte).unwrap_or_default()
}

/// Riga e colonna (entrambe da 1, colonna in caratteri) di un offset in byte.
pub fn line_column(source: &Source, byte: usize) -> (usize, usize) {
    let text = source.text();
    let mut byte = byte.min(text.len());
    while !text.is_char_boundary(byte) {
        byte -= 1;
    }
    let (line, column) = source.lines().byte_to_line_column(byte).unwrap_or_default();
    (line + 1, column + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    // "è" = 2 byte / 1 unità; "😀" = 4 byte / 2 unità.
    const TEXT: &str = "aè😀b\nx";

    #[test]
    fn round_trip_on_every_char_boundary() {
        let source = Source::detached(TEXT);
        for (byte, _) in TEXT.char_indices().chain([(TEXT.len(), ' ')]) {
            let utf16 = byte_to_utf16(&source, byte);
            assert_eq!(utf16, TEXT[..byte].encode_utf16().count());
            assert_eq!(utf16_to_byte(&source, utf16), byte);
        }
    }

    #[test]
    fn out_of_range_and_unaligned_offsets_are_clamped() {
        let source = Source::detached(TEXT);
        assert_eq!(utf16_to_byte(&source, 999), TEXT.len());
        assert_eq!(byte_to_utf16(&source, 999), TEXT.encode_utf16().count());
        assert_eq!(byte_to_utf16(&source, 2), 1); // dentro "è"
    }

    #[test]
    fn line_and_column_count_characters() {
        let source = Source::detached(TEXT);
        assert_eq!(line_column(&source, TEXT.find('b').unwrap()), (1, 4));
        assert_eq!(line_column(&source, TEXT.find('x').unwrap()), (2, 1));
    }
}
