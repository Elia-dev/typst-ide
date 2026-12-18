mod common;

use common::fixture;
use serde_json::json;

#[test]
fn error_position_is_in_utf16_with_line_and_column() {
    // "è😀" precede l'errore: byte e unità UTF-16 divergono.
    let f = fixture(&[("main.typ", "è😀\n  è #nope\n")]);
    let data = f.next("diagnostics");
    let error = &data["items"][0];
    assert_eq!(error["severity"], "error");
    assert!(error["message"].as_str().unwrap().contains("nope"));
    let location = &error["location"];
    let text = "è😀\n  è #";
    let from = text.encode_utf16().count();
    assert_eq!(location["path"], "main.typ");
    assert_eq!(location["from"], from);
    assert_eq!(location["to"], from + 4);
    assert_eq!((location["line"].as_u64(), location["column"].as_u64()), (Some(2), Some(6)));
}

#[test]
fn errors_in_other_files_and_warnings_are_reported() {
    let f = fixture(&[
        ("main.typ", "#include \"cap/a.typ\"\n"),
        ("cap/a.typ", "#set text(font: \"non esiste\")\nx"),
    ]);
    let data = f.next("diagnostics");
    assert_eq!(data["items"][0]["severity"], "warning");
    assert_eq!(data["items"][0]["location"]["path"], "cap/a.typ");

    f.open("cap/a.typ");
    f.engine
        .request(
            "doc.change",
            json!({ "path": "cap/a.typ", "version": 1,
                    "changes": [{ "from": 0, "to": 0, "insert": "#boom\n" }] }),
        )
        .unwrap();
    loop {
        let data = f.next("diagnostics");
        if data["versions"]["cap/a.typ"] == 1 {
            assert_eq!(data["items"][0]["severity"], "error");
            assert_eq!(data["items"][0]["location"]["line"], 1);
            break;
        }
    }
}

#[test]
fn saving_refuses_to_overwrite_external_changes() {
    let f = fixture(&[("main.typ", "uno")]);
    f.open("main.typ");
    let change = json!({ "path": "main.typ", "version": 1,
                         "changes": [{ "from": 3, "to": 3, "insert": " due" }] });
    f.engine.request("doc.change", change.clone()).unwrap();
    // La stessa versione due volte indica un disallineamento.
    assert_eq!(f.engine.request("doc.change", change).unwrap_err().code, "stale");

    std::fs::write(f.dir.path().join("main.typ"), "esterno").unwrap();
    let save = f.engine.request("doc.save", json!({ "path": "main.typ" }));
    assert_eq!(save.unwrap_err().code, "conflict");
    f.engine.request("doc.save", json!({ "path": "main.typ", "force": true })).unwrap();
    assert_eq!(std::fs::read_to_string(f.dir.path().join("main.typ")).unwrap(), "uno due");
}
