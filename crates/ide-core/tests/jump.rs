mod common;

use common::{Fixture, fixture};
use serde_json::{Value, json};

const MAIN: &str = "#set page(width: 300pt, height: 300pt, margin: 20pt)
Perché *funziona* così

#image(\"q.svg\", width: 40pt)

#link(\"https://example.org\")[collegamento]

#include \"altro.typ\"
";
const OTHER: &str = "Secondo capitolo";
const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>";

fn ready() -> (Fixture, u64) {
    let f = fixture(&[("main.typ", MAIN), ("altro.typ", OTHER), ("q.svg", SVG)]);
    let revision = f.next("compile.result")["revision"].as_u64().unwrap();
    (f, revision)
}

fn utf16(text: &str, needle: &str) -> usize {
    text[..text.find(needle).unwrap()].encode_utf16().count()
}

/// Posizione in pagina di un pezzo di sorgente, tramite il salto inverso.
fn locate(f: &Fixture, path: &str, offset: usize) -> (usize, f64, f64) {
    let found = f.engine.request("jump.fromCursor", json!({ "path": path, "offset": offset }));
    let p = &found.unwrap()[0];
    (p["page"].as_u64().unwrap() as usize, p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())
}

fn click(f: &Fixture, revision: u64, page: usize, x: f64, y: f64) -> Value {
    f.engine
        .request("jump.fromClick", json!({ "revision": revision, "page": page, "x": x, "y": y }))
        .unwrap()
}

#[test]
fn click_on_text_returns_the_source_position() {
    let (f, revision) = ready();
    for needle in ["Perché", "funziona", "così"] {
        let start = utf16(MAIN, needle);
        let (page, x, y) = locate(&f, "main.typ", start + 1);
        // Metà sinistra del primo glifo: il cursore va prima della lettera.
        let target = click(&f, revision, page, x + 1.0, y - 3.0);
        assert_eq!(target, json!({ "kind": "file", "path": "main.typ", "offset": start }));
    }
}

#[test]
fn click_follows_included_files() {
    let (f, revision) = ready();
    let (page, x, y) = locate(&f, "altro.typ", 3);
    let target = click(&f, revision, page, x + 1.0, y - 3.0);
    assert_eq!(target, json!({ "kind": "file", "path": "altro.typ", "offset": 0 }));
}

#[test]
fn click_on_image_link_and_empty_space() {
    let (f, revision) = ready();
    let (_, x, y) = locate(&f, "main.typ", utf16(MAIN, "Perché") + 1);
    // L'immagine sta sotto la prima riga (si parte oltre i discendenti).
    let image = (8..60)
        .map(|i| click(&f, revision, 0, x + 20.0, y + f64::from(i)))
        .find(|t| !t.is_null())
        .unwrap();
    assert_eq!(image["path"], "main.typ");
    let offset = image["offset"].as_u64().unwrap() as usize;
    let image_call = utf16(MAIN, "image(");
    assert!((image_call..image_call + 24).contains(&offset), "{offset}");

    let (page, x, y) = locate(&f, "main.typ", utf16(MAIN, "collegamento") + 1);
    let link = click(&f, revision, page, x + 2.0, y - 3.0);
    assert_eq!(link, json!({ "kind": "url", "url": "https://example.org" }));

    assert!(click(&f, revision, 0, 290.0, 290.0).is_null());
    assert!(click(&f, revision, 99, 1.0, 1.0).is_null());
}
