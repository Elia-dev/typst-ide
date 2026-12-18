//! Stampa le attribuzioni dei dati di terzi incorporati da Typst (stili CSL,
//! sintassi e temi), che i file di licenza delle crate non riportano.
//! Usato da `scripts/licenses.mjs`.

use hayagriva::archive::ArchivedStyle;

fn main() {
    println!("Stili e localizzazioni CSL (Citation Style Language), CC BY-SA 3.0");
    println!("https://creativecommons.org/licenses/by-sa/3.0/");
    println!("https://github.com/citation-style-language/styles");
    println!("https://github.com/citation-style-language/locales\n");
    for archived in ArchivedStyle::all() {
        let style = archived.get();
        let info = style.info();
        let people: Vec<&str> = info
            .authors
            .iter()
            .chain(&info.contributors)
            .map(|p| p.name.as_str())
            .collect();
        println!("- {} <{}>", info.title.value, info.id);
        if !people.is_empty() {
            println!("  di: {}", people.join(", "));
        }
    }

    let listing = two_face::acknowledgement::listing();
    for license in listing.for_syntaxes().iter().chain(listing.for_themes()) {
        println!("\n----- {} -----\n", license.rel_path.display());
        println!("{}", license.text.trim_end());
    }
}
