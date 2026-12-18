//! `rust-embed` richiede che la cartella esista anche prima di costruire il
//! frontend (es. per `cargo test` su un clone pulito).

fn main() {
    let dist = std::path::Path::new("../../frontend/dist");
    let _ = std::fs::create_dir_all(dist);
    println!("cargo::rerun-if-changed=../../frontend/dist");
}
