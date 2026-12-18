//! Esportazione in PDF, PNG e SVG.

use typst::diag::SourceDiagnostic;
use typst_layout::PagedDocument;

use crate::protocol::{Error, Result};
use crate::world::Snapshot;

/// Risoluzione delle immagini PNG: 144 punti per pollice.
const PIXEL_PER_PT: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Png,
    Svg,
}

impl Format {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "pdf" => Ok(Self::Pdf),
            "png" => Ok(Self::Png),
            "svg" => Ok(Self::Svg),
            _ => Err(Error::invalid(format!("formato sconosciuto: {name}"))),
        }
    }
}

fn failed(errors: &[SourceDiagnostic]) -> Error {
    let first = errors.first().map(|e| e.message.to_string()).unwrap_or_default();
    Error::new("compile", format!("esportazione non riuscita: {first}"))
}

/// Compila lo stato attuale (non l'ultima anteprima) e lo esporta. `page`
/// (da 0) vale per i formati a pagina singola.
pub fn export(world: &Snapshot, format: Format, page: usize) -> Result<Vec<u8>> {
    let document =
        typst::compile::<PagedDocument>(world).output.map_err(|errors| failed(&errors))?;
    let single = || document.pages().get(page).ok_or_else(|| Error::invalid("pagina inesistente"));
    Ok(match format {
        Format::Pdf => typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default())
            .map_err(|errors| failed(&errors))?,
        Format::Svg => typst_svg::svg(single()?, &typst_svg::SvgOptions::default()).into_bytes(),
        Format::Png => {
            let options = typst_render::RenderOptions {
                pixel_per_pt: PIXEL_PER_PT.into(),
                render_bleed: false,
            };
            typst_render::render(single()?, &options)
                .encode_png()
                .map_err(|e| Error::new("export", e.to_string()))?
        }
    })
}
