mod common;

use common::fixture;

#[test]
fn exports_the_current_state_in_all_formats() {
    let f =
        fixture(&[("main.typ", "#set page(width: 100pt, height: 50pt)\nuno\n#pagebreak()\ndue")]);
    let (name, pdf) = f.engine.export("pdf", 0).unwrap();
    assert_eq!(name, "main.pdf");
    assert!(pdf.starts_with(b"%PDF-"));
    let (name, png) = f.engine.export("png", 1).unwrap();
    assert_eq!(name, "main-2.png");
    assert!(png.starts_with(b"\x89PNG"));
    assert!(f.engine.export("svg", 0).unwrap().1.starts_with(b"<svg"));
    assert!(f.engine.export("png", 9).is_err());
    assert!(f.engine.export("exe", 0).is_err());
}
