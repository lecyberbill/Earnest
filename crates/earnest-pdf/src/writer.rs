//! Serialisation PDF 1.4 : objets numerotes, table xref a offsets exacts, trailer.

use std::io::Write as _;

use crate::fonts;
use crate::layout::{Op, Page, TextOp, PAGE_H, PAGE_W};
use crate::PdfSpec;

const CATALOG_ID: usize = 1;
const PAGES_ID: usize = 2;
const FONT_REGULAR_ID: usize = 3;
const FONT_BOLD_ID: usize = 4;
const FONT_OBLIQUE_ID: usize = 5;
const FIRST_PAGE_ID: usize = 6;

const STROKE_W: f32 = 0.6;
const RULE_W: f32 = 0.5;

/// Serialise le document complet en un fichier PDF 1.4 valide.
pub(crate) fn render(pages: &[Page], spec: &PdfSpec) -> Vec<u8> {
    let fallback = [Page { ops: Vec::new() }];
    let pages: &[Page] = if pages.is_empty() { &fallback } else { pages };
    let n_pages = pages.len();

    let info_id = FIRST_PAGE_ID + 2 * n_pages;
    let n_obj = info_id;
    let mut offsets = vec![0usize; n_obj + 1];
    let mut buf: Vec<u8> = Vec::with_capacity(16 * 1024);

    buf.extend_from_slice(b"%PDF-1.4\n");
    buf.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");

    // 1 : catalogue du document.
    offsets[CATALOG_ID] = buf.len();
    let _ = writeln!(
        buf,
        "{CATALOG_ID} 0 obj\n<< /Type /Catalog /Pages {PAGES_ID} 0 R >>\nendobj"
    );

    // 2 : arbre des pages.
    offsets[PAGES_ID] = buf.len();
    let _ = write!(buf, "{PAGES_ID} 0 obj\n<< /Type /Pages /Kids [");
    for index in 0..n_pages {
        let page_id = FIRST_PAGE_ID + 2 * index;
        let _ = write!(buf, "{page_id} 0 R ");
    }
    let _ = writeln!(buf, "] /Count {n_pages} >>\nendobj");

    // 3, 4, 5 : les trois polices standard en WinAnsiEncoding.
    for (id, name) in [
        (FONT_REGULAR_ID, fonts::Font::Regular),
        (FONT_BOLD_ID, fonts::Font::Bold),
        (FONT_OBLIQUE_ID, fonts::Font::Oblique),
    ] {
        offsets[id] = buf.len();
        let base = name.base_name();
        let _ = writeln!(
            buf,
            "{id} 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding >>\nendobj"
        );
    }

    // Objets page + flux de contenu, enregistres dans l'ordre d'ecriture.
    for (index, page) in pages.iter().enumerate() {
        let page_id = FIRST_PAGE_ID + 2 * index;
        let content_id = page_id + 1;

        offsets[page_id] = buf.len();
        let _ = writeln!(
            buf,
            "{page_id} 0 obj\n<< /Type /Page /Parent {PAGES_ID} 0 R /MediaBox [0 0 {PAGE_W:.0} {PAGE_H:.0}] /Resources << /Font << /F1 {FONT_REGULAR_ID} 0 R /F2 {FONT_BOLD_ID} 0 R /F3 {FONT_OBLIQUE_ID} 0 R >> >> /Contents {content_id} 0 R >>\nendobj"
        );

        let content = render_content(&page.ops);
        offsets[content_id] = buf.len();
        let length = content.len();
        let _ = writeln!(buf, "{content_id} 0 obj\n<< /Length {length} >>\nstream");
        buf.extend_from_slice(&content);
        buf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    // Dictionnaire d'information (titre, auteur, producteur).
    offsets[info_id] = buf.len();
    let _ = write!(buf, "{info_id} 0 obj\n<< /Title (");
    buf.extend_from_slice(&fonts::to_pdf_literal(&spec.title));
    buf.extend_from_slice(b") /Author (");
    buf.extend_from_slice(&fonts::to_pdf_literal(spec.author.as_deref().unwrap_or("")));
    buf.extend_from_slice(b") /Subject (");
    buf.extend_from_slice(&fonts::to_pdf_literal(
        spec.subtitle.as_deref().unwrap_or(""),
    ));
    buf.extend_from_slice(
        b") /Producer (earnest-pdf) /Creator (earnest-pdf) /CreationDate (D:20240101000000Z) >>\nendobj\n",
    );

    // Table xref : une entree de 20 octets par objet, offset sur 10 chiffres.
    let xref_offset = buf.len();
    let size = n_obj + 1;
    let _ = writeln!(buf, "xref\n0 {size}");
    buf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.iter().skip(1) {
        let _ = writeln!(buf, "{offset:010} 00000 n ");
    }

    let _ = write!(
        buf,
        "trailer\n<< /Size {size} /Root {CATALOG_ID} 0 R /Info {info_id} 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
    );

    buf
}

/// Traduit les operations de composition en flux de contenu PDF.
fn render_content(ops: &[Op]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(2048);
    for op in ops {
        match op {
            Op::Text(text) => write_text(&mut out, text),
            Op::FillRect { x, y, w, h, rgb } => {
                let (r, g, b) = *rgb;
                let _ = writeln!(
                    out,
                    "{r:.3} {g:.3} {b:.3} rg {x:.2} {y:.2} {w:.2} {h:.2} re f"
                );
            }
            Op::StrokeRect { x, y, w, h, rgb } => {
                let (r, g, b) = *rgb;
                let _ = writeln!(
                    out,
                    "{r:.3} {g:.3} {b:.3} RG {STROKE_W:.2} w {x:.2} {y:.2} {w:.2} {h:.2} re S"
                );
            }
            Op::HLine { x1, x2, y, rgb } => {
                let (r, g, b) = *rgb;
                let _ = writeln!(
                    out,
                    "{r:.3} {g:.3} {b:.3} RG {RULE_W:.2} w {x1:.2} {y:.2} m {x2:.2} {y:.2} l S"
                );
            }
            Op::VLine { x, y1, y2, rgb } => {
                let (r, g, b) = *rgb;
                let _ = writeln!(
                    out,
                    "{r:.3} {g:.3} {b:.3} RG {STROKE_W:.2} w {x:.2} {y1:.2} m {x:.2} {y2:.2} l S"
                );
            }
        }
    }
    out
}

fn write_text(out: &mut Vec<u8>, text: &TextOp) {
    let (r, g, b) = text.rgb;
    let resource = text.font.resource();
    let size = text.size;
    let x = text.x;
    let y = text.y;
    let _ = write!(
        out,
        "BT /{resource} {size:.2} Tf {r:.3} {g:.3} {b:.3} rg 1 0 0 1 {x:.2} {y:.2} Tm ("
    );
    out.extend_from_slice(&text.literal);
    out.extend_from_slice(b") Tj ET\n");
}
