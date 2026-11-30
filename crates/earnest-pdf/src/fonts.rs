//! Encodage WinAnsiEncoding, metriques Helvetica et echappement des litteraux PDF.
//!
//! Regle structurante : la conversion Unicode -> WinAnsi se fait AVANT l'echappement
//! des delimiteurs `(` `)` `\`, sinon les octets d'un caractere accentue finiraient
//! echappes separement.

/// Police standard PDF utilisee pour composer le document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Font {
    Regular,
    Bold,
    Oblique,
}

impl Font {
    /// Nom de base de la police tel qu'il apparait dans le dictionnaire /Font.
    pub(crate) fn base_name(self) -> &'static str {
        match self {
            Font::Regular => "Helvetica",
            Font::Bold => "Helvetica-Bold",
            Font::Oblique => "Helvetica-Oblique",
        }
    }

    /// Nom de ressource exposee dans le dictionnaire /Resources du document.
    pub(crate) fn resource(self) -> &'static str {
        match self {
            Font::Regular => "F1",
            Font::Bold => "F2",
            Font::Oblique => "F3",
        }
    }

    fn widths(self) -> &'static [u16; 256] {
        match self {
            Font::Bold => &BOLD_WIDTHS,
            Font::Regular | Font::Oblique => &REGULAR_WIDTHS,
        }
    }
}

/// Largeurs AFM Helvetica (1/1000 em), indexees par code WinAnsi.
const REGULAR_WIDTHS: [u16; 256] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 0,
    556, 0, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0,
    0, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 0, 500, 667,
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    556, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
    278, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];

/// Largeurs AFM Helvetica-Bold (1/1000 em), indexees par code WinAnsi.
const BOLD_WIDTHS: [u16; 256] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611,
    975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556,
    333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611,
    611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584, 0,
    556, 0, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0,
    0, 278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 0, 500, 667,
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 611, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    611, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
    278, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
];

/// Convertit un caractere Unicode en octet WinAnsiEncoding (octet unique).
///
/// Les caracteres non representables sont remplaces par `?` pour ne jamais
/// produire de caractere casse dans le PDF.
pub(crate) fn to_winansi(c: char) -> u8 {
    match c {
        '\u{20AC}' => 0x80,
        '\u{201A}' => 0x82,
        '\u{0192}' => 0x83,
        '\u{201E}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{02C6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{0160}' => 0x8A,
        '\u{2039}' => 0x8B,
        '\u{0152}' => 0x8C,
        '\u{017D}' => 0x8E,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{02DC}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{0161}' => 0x9A,
        '\u{203A}' => 0x9B,
        '\u{0153}' => 0x9C,
        '\u{017E}' => 0x9E,
        '\u{0178}' => 0x9F,
        '\t' | '\n' | '\r' => b' ',
        _ => match c as u32 {
            code @ 0x20..=0x7E => code as u8,
            code @ 0xA0..=0xFF => code as u8,
            _ => b'?',
        },
    }
}

/// Remplacement ASCII propre pour les symboles courants hors WinAnsiEncoding.
fn unicode_fallback(c: char) -> Option<&'static str> {
    match c {
        '\u{2192}' => Some("->"),
        '\u{2190}' => Some("<-"),
        '\u{2194}' => Some("<->"),
        '\u{2191}' => Some("^"),
        '\u{2193}' => Some("v"),
        '\u{2265}' => Some(">="),
        '\u{2264}' => Some("<="),
        '\u{2260}' => Some("!="),
        '\u{2248}' => Some("~="),
        '\u{2212}' => Some("-"),
        '\u{2713}' | '\u{2714}' => Some("[v]"),
        '\u{2717}' | '\u{2718}' => Some("[x]"),
        '\u{2605}' => Some("*"),
        '\u{00A0}' | '\u{202F}' | '\u{2009}' => Some(" "),
        _ => None,
    }
}

fn push_pdf_byte(out: &mut Vec<u8>, byte: u8) {
    match byte {
        b'(' | b')' | b'\\' => {
            out.push(b'\\');
            out.push(byte);
        }
        0x00..=0x1F | 0x7F => out.push(b' '),
        _ => out.push(byte),
    }
}

/// Encode une chaine en litteral PDF : octets WinAnsi + echappement de `(` `)` `\`.
pub(crate) fn to_pdf_literal(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        if let Some(fb) = unicode_fallback(c) {
            for b in fb.bytes() {
                push_pdf_byte(&mut out, b);
            }
        } else {
            push_pdf_byte(&mut out, to_winansi(c));
        }
    }
    out
}

/// Largeur typographique d'une chaine, en points, pour une taille donnee.
pub(crate) fn text_width(text: &str, font: Font, size: f32) -> f32 {
    let widths = font.widths();
    let mut total: u32 = 0;
    for c in text.chars() {
        if let Some(fb) = unicode_fallback(c) {
            for b in fb.bytes() {
                total += u32::from(widths[usize::from(b)]);
            }
        } else {
            total += u32::from(widths[usize::from(to_winansi(c))]);
        }
    }
    total as f32 * size / 1000.0
}
