mod common;

use common::fixture;
use serde_json::json;

#[test]
fn file_operations_keep_main_and_never_overwrite() {
    let f = fixture(&[("main.typ", "= A"), ("cap/a.typ", "a")]);
    let call = |method: &str, params| f.engine.request(method, params);

    call("fs.create", json!({ "path": "note.typ" })).unwrap();
    assert_eq!(call("fs.create", json!({ "path": "note.typ" })).unwrap_err().code, "exists");
    let taken = call("fs.rename", json!({ "from": "note.typ", "to": "main.typ" }));
    assert_eq!(taken.unwrap_err().code, "exists");
    assert!(call("fs.rename", json!({ "from": "cap", "to": "cap/dentro" })).is_err());
    assert!(call("fs.create", json!({ "path": "../fuori" })).is_err());

    call("project.setMain", json!({ "path": "cap/a.typ" })).unwrap();
    let info = call("fs.rename", json!({ "from": "cap", "to": "capitoli" })).unwrap();
    assert_eq!(info["main"], "capitoli/a.typ");

    let info = call("fs.delete", json!({ "path": "capitoli", "permanent": true })).unwrap();
    assert_eq!(info["main"], "main.typ");

    f.engine.upload("img/x.png", b"123", false).unwrap();
    assert_eq!(f.engine.upload("img/x.png", b"4", false).unwrap_err().code, "exists");
    f.engine.upload("img/x.png", b"4", true).unwrap();
    assert_eq!(f.engine.read_file("img/x.png").unwrap(), b"4");
}

#[test]
fn external_changes_are_noticed() {
    let f = fixture(&[("main.typ", "uno")]);
    f.open("main.typ");
    f.compiled();
    std::fs::write(f.dir.path().join("main.typ"), "da fuori").unwrap();
    let change = f.next("doc.externalChange");
    assert_eq!(change, json!({ "path": "main.typ", "kind": "changed" }));

    std::fs::write(f.dir.path().join("nuovo.typ"), "").unwrap();
    loop {
        let data = f.next("fs.changed");
        if data["tree"].as_array().unwrap().iter().any(|e| e["path"] == "nuovo.typ") {
            break;
        }
    }
}
