mod common;

use common::{Fixture, fixture};
use serde_json::{Value, json};

const FILES: &[(&str, &str)] = &[
    ("main.typ", "= Titolo <cap>\n"),
    ("doc/pagina.typ", ""),
    ("doc/sez.typ", "x"),
    ("img/foto.png", "non letto"),
    ("img/logo.svg", "<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'/>"),
    ("dati/a.csv", "1,2"),
    ("dati/b.json", "{}"),
    ("rif.bib", ""),
    (".nascosto/x.png", ""),
];

/// Apre `path`, ne sostituisce il contenuto con `text` e interroga il punto
/// indicato da `|`.
fn query(f: &Fixture, path: &str, text: &str, method: &str) -> Value {
    let cursor = text.find('|').expect("cursore");
    let offset = text[..cursor].encode_utf16().count();
    let text = text.replacen('|', "", 1);
    f.engine.request("doc.open", json!({ "path": path, "text": text })).unwrap();
    f.engine
        .request(method, json!({ "path": path, "offset": offset, "explicit": true }))
        .unwrap()
}

fn paths(f: &Fixture, path: &str, text: &str) -> Vec<String> {
    let result = query(f, path, text, "ide.complete");
    let mut out: Vec<String> = result["options"]
        .as_array()
        .map(|options| {
            options
                .iter()
                .filter(|o| o["kind"] == "path" || o["kind"] == "dir")
                .map(|o| o["label"].as_str().unwrap().replace('"', ""))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

#[test]
fn paths_are_relative_to_the_file_and_filtered_by_extension() {
    let f = fixture(FILES);
    assert_eq!(
        paths(&f, "doc/pagina.typ", "#image(\"|\")"),
        ["../img/", "../img/foto.png", "../img/logo.svg"]
    );
    assert_eq!(paths(&f, "doc/pagina.typ", "#include \"|\""), ["../main.typ", "sez.typ"]);
    assert_eq!(paths(&f, "main.typ", "#import \"|\""), ["doc/", "doc/pagina.typ", "doc/sez.typ"]);
    assert_eq!(paths(&f, "main.typ", "#csv(\"|\")"), ["dati/", "dati/a.csv"]);
    assert_eq!(paths(&f, "main.typ", "#json(\"|\")"), ["dati/", "dati/b.json"]);
    assert_eq!(paths(&f, "main.typ", "#bibliography(\"|\")"), ["rif.bib"]);
    let all = paths(&f, "main.typ", "#read(\"|\")");
    assert!(all.contains(&"img/foto.png".to_string()) && all.contains(&"dati/a.csv".to_string()));
    assert!(all.iter().all(|p| !p.contains("nascosto")));
}

#[test]
fn completes_builtins_user_definitions_and_labels() {
    let f = fixture(FILES);
    f.compiled();
    let labels = |text: &str| -> Vec<String> {
        query(&f, "main.typ", text, "ide.complete")["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["label"].as_str().unwrap().to_string())
            .collect()
    };
    assert!(labels("#let mia-funzione(a) = a\n#mia|").contains(&"mia-funzione".to_string()));
    assert!(labels("#ta|").contains(&"table".to_string()));
    assert!(labels("#table(col|)").contains(&"columns".to_string()));
    assert!(labels("$ sym.|$").contains(&"arrow".to_string()));
    assert!(labels("= Titolo <cap>\n@|").contains(&"cap".to_string()));
}

#[test]
fn signature_tracks_the_active_parameter() {
    let f = fixture(FILES);
    let active = |text: &str| -> (String, String) {
        let s = query(&f, "main.typ", text, "ide.signature");
        let index = s["active"].as_u64().unwrap() as usize;
        let label = s["params"][index]["label"].as_str().unwrap().to_string();
        (s["name"].as_str().unwrap().to_string(), label.split(':').next().unwrap().to_string())
    };
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(active("#let f(uno, due, tre: 1) = 0\n#f(1, |)"), pair("f", "due"));
    assert_eq!(active("#let f(uno, due, tre: 1) = 0\n#f(tre: |)"), pair("f", "tre"));
    assert_eq!(active("#image(\"a\", width: |)"), pair("image", "width"));
    assert_eq!(active("#set text(size: |)"), pair("text", "size"));
    assert!(query(&f, "main.typ", "#image(\"a\")|", "ide.signature").is_null());
}

#[test]
fn hover_and_definition() {
    let f = fixture(FILES);
    let hover = query(&f, "main.typ", "#ima|ge(\"img/logo.svg\")", "ide.tooltip");
    assert!(hover["docs"].as_str().unwrap().len() > 10);
    let hover = query(&f, "main.typ", "#image(\"img/|logo.svg\")", "ide.tooltip");
    assert_eq!(hover["image"], "img/logo.svg");
    let place = query(&f, "main.typ", "#let saluto = 1\n#salu|to", "ide.definition");
    assert_eq!(place, json!({ "path": "main.typ", "offset": 5 }));
    let place = query(&f, "main.typ", "#include \"doc/s|ez.typ\"", "ide.definition");
    assert!(place.is_null() || place["path"] == "doc/sez.typ");
}
