//! Riduce la documentazione di Typst al primo paragrafo, in testo semplice.

pub fn summary(docs: &str) -> String {
    let paragraph: Vec<&str> = docs
        .trim()
        .lines()
        .take_while(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with("```") && !line.starts_with('=')
        })
        .map(str::trim)
        .collect();
    paragraph.join(" ").replace('`', "")
}
