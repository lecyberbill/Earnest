//! Moteur de composition A4 (595 x 842 pt) : word-wrap, pagination, tableaux.

use crate::fonts::{self, Font};
use crate::{PdfSection, PdfSpec, PdfTable};

pub(crate) const PAGE_W: f32 = 595.0;
pub(crate) const PAGE_H: f32 = 842.0;

const MARGIN_LEFT: f32 = 56.7;
const MARGIN_TOP: f32 = 70.0;
const MARGIN_BOTTOM: f32 = 56.7;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN_LEFT;

const FOOTER_LINE_Y: f32 = 46.0;
const FOOTER_BASELINE_Y: f32 = 32.0;
const FOOTER_SIZE: f32 = 8.5;

const BODY_SIZE: f32 = 10.5;
const BODY_LEADING: f32 = 14.0;

const TITLE_SIZE: f32 = 20.0;
const TITLE_LEADING: f32 = 24.0;
const SUBTITLE_SIZE: f32 = 12.5;
const SUBTITLE_LEADING: f32 = 17.0;
const META_SIZE: f32 = 9.0;
const META_LEADING: f32 = 13.0;

const TABLE_SIZE: f32 = 9.0;
const TABLE_LEADING: f32 = 11.0;
const CELL_PAD_X: f32 = 4.0;
const CELL_PAD_Y: f32 = 3.0;
const MIN_ROW_H: f32 = 16.0;

const INK: (f32, f32, f32) = (0.10, 0.11, 0.13);
const MUTED: (f32, f32, f32) = (0.42, 0.44, 0.48);
const RULE_COLOR: (f32, f32, f32) = (0.80, 0.81, 0.85);
const GRID_COLOR: (f32, f32, f32) = (0.62, 0.64, 0.68);
const HEADER_BG: (f32, f32, f32) = (0.16, 0.32, 0.53);
const ROW_BG: (f32, f32, f32) = (0.941, 0.949, 0.969);
const HEADER_FG: (f32, f32, f32) = (1.0, 1.0, 1.0);

/// Operation de dessin, exprimee en coordonnees PDF (origine en bas a gauche).
pub(crate) enum Op {
    Text(TextOp),
    FillRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: (f32, f32, f32),
    },
    StrokeRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: (f32, f32, f32),
    },
    HLine {
        x1: f32,
        x2: f32,
        y: f32,
        rgb: (f32, f32, f32),
    },
    VLine {
        x: f32,
        y1: f32,
        y2: f32,
        rgb: (f32, f32, f32),
    },
}

pub(crate) struct TextOp {
    pub x: f32,
    pub y: f32,
    pub font: Font,
    pub size: f32,
    pub rgb: (f32, f32, f32),
    pub literal: Vec<u8>,
}

pub(crate) struct Page {
    pub ops: Vec<Op>,
}

impl Page {
    fn new() -> Self {
        Self { ops: Vec::new() }
    }

    fn push(&mut self, op: Op) {
        self.ops.push(op);
    }
}

/// Compose le document complet puis ajoute les pieds de page numerotes.
pub(crate) fn compose(spec: &PdfSpec) -> Vec<Page> {
    let mut composer = Composer::new();
    composer.title(&spec.title);
    if let Some(subtitle) = spec.subtitle.as_deref() {
        composer.subtitle(subtitle);
    }
    if let Some(author) = spec.author.as_deref() {
        composer.meta_line(&format!("Auteur : {author}"));
    }
    composer.rule();
    for section in &spec.sections {
        composer.section(section);
    }
    composer.finish()
}

struct Composer {
    pages: Vec<Page>,
    y: f32,
}

impl Composer {
    fn new() -> Self {
        Self {
            pages: vec![Page::new()],
            y: PAGE_H - MARGIN_TOP,
        }
    }

    fn page_mut(&mut self) -> &mut Page {
        if self.pages.is_empty() {
            self.pages.push(Page::new());
        }
        self.pages.last_mut().expect("une page est toujours ouverte")
    }

    fn space_left(&self) -> f32 {
        self.y - MARGIN_BOTTOM
    }

    fn new_page(&mut self) {
        self.pages.push(Page::new());
        self.y = PAGE_H - MARGIN_TOP;
    }

    fn ensure(&mut self, height: f32) {
        if self.space_left() < height {
            self.new_page();
        }
    }

    fn text(&mut self, x: f32, y: f32, font: Font, size: f32, rgb: (f32, f32, f32), value: &str) {
        if value.is_empty() {
            return;
        }
        let literal = fonts::to_pdf_literal(value);
        self.page_mut().push(Op::Text(TextOp {
            x,
            y,
            font,
            size,
            rgb,
            literal,
        }));
    }

    fn title(&mut self, value: &str) {
        for line in wrap(value, Font::Bold, TITLE_SIZE, CONTENT_W) {
            self.ensure(TITLE_LEADING);
            let baseline = self.y - TITLE_SIZE;
            self.text(MARGIN_LEFT, baseline, Font::Bold, TITLE_SIZE, INK, &line);
            self.y -= TITLE_LEADING;
        }
        self.y -= 2.0;
    }

    fn subtitle(&mut self, value: &str) {
        for line in wrap(value, Font::Oblique, SUBTITLE_SIZE, CONTENT_W) {
            self.ensure(SUBTITLE_LEADING);
            let baseline = self.y - SUBTITLE_SIZE;
            self.text(MARGIN_LEFT, baseline, Font::Oblique, SUBTITLE_SIZE, MUTED, &line);
            self.y -= SUBTITLE_LEADING;
        }
        self.y -= 2.0;
    }

    fn meta_line(&mut self, value: &str) {
        for line in wrap(value, Font::Regular, META_SIZE, CONTENT_W) {
            self.ensure(META_LEADING);
            let baseline = self.y - META_SIZE;
            self.text(MARGIN_LEFT, baseline, Font::Regular, META_SIZE, MUTED, &line);
            self.y -= META_LEADING;
        }
    }

    fn rule(&mut self) {
        self.ensure(12.0);
        self.y -= 4.0;
        let y = self.y;
        self.page_mut().push(Op::HLine {
            x1: MARGIN_LEFT,
            x2: MARGIN_LEFT + CONTENT_W,
            y,
            rgb: RULE_COLOR,
        });
        self.y -= 10.0;
    }

    fn section(&mut self, section: &PdfSection) {
        if let Some(heading) = section.heading.as_deref() {
            self.heading(heading, section.level);
        }
        for paragraph in &section.paragraphs {
            self.paragraph(paragraph);
        }
        for bullet in &section.bullets {
            self.bullet(bullet);
        }
        if let Some(table) = section.table.as_ref() {
            self.table(table);
        }
    }

    fn heading(&mut self, value: &str, level: u8) {
        let (size, leading) = match level {
            0 => (16.0, 21.0),
            1 => (13.5, 18.0),
            2 => (12.0, 16.0),
            _ => (11.0, 15.0),
        };
        self.y -= 10.0;
        for line in wrap(value, Font::Bold, size, CONTENT_W) {
            self.ensure(leading);
            let baseline = self.y - size;
            self.text(MARGIN_LEFT, baseline, Font::Bold, size, INK, &line);
            self.y -= leading;
        }
        self.y -= 4.0;
    }

    fn paragraph(&mut self, value: &str) {
        for raw in value.split('\n') {
            for line in wrap(raw, Font::Regular, BODY_SIZE, CONTENT_W) {
                self.ensure(BODY_LEADING);
                let baseline = self.y - BODY_SIZE;
                self.text(MARGIN_LEFT, baseline, Font::Regular, BODY_SIZE, INK, &line);
                self.y -= BODY_LEADING;
            }
        }
        self.y -= 4.0;
    }

    fn bullet(&mut self, value: &str) {
        let indent = 12.0;
        let mut first = true;
        for line in wrap(value, Font::Regular, BODY_SIZE, CONTENT_W - indent) {
            self.ensure(BODY_LEADING);
            let baseline = self.y - BODY_SIZE;
            if first {
                self.text(MARGIN_LEFT + 2.0, baseline, Font::Regular, BODY_SIZE, INK, "\u{2022}");
                first = false;
            }
            self.text(MARGIN_LEFT + indent, baseline, Font::Regular, BODY_SIZE, INK, &line);
            self.y -= BODY_LEADING;
        }
        self.y -= 2.0;
    }

    fn table(&mut self, table: &PdfTable) {
        let ncols = column_count(table);
        if ncols == 0 {
            return;
        }
        let col_w = CONTENT_W / ncols as f32;
        let cell_w = (col_w - 2.0 * CELL_PAD_X).max(8.0);

        self.y -= 6.0;

        let header_cells: Vec<String> = (0..ncols)
            .map(|i| table.headers.get(i).cloned().unwrap_or_default())
            .collect();
        let header_lines: Vec<Vec<String>> = header_cells
            .iter()
            .map(|cell| cell_lines(cell, Font::Bold, cell_w))
            .collect();
        let header_h = row_height(&header_lines);
        self.ensure(header_h + 4.0);
        self.draw_row(&header_lines, col_w, header_h, true, false);

        for (index, row) in table.rows.iter().enumerate() {
            let cells: Vec<String> = (0..ncols)
                .map(|i| row.get(i).cloned().unwrap_or_default())
                .collect();
            let lines: Vec<Vec<String>> = cells
                .iter()
                .map(|cell| cell_lines(cell, Font::Regular, cell_w))
                .collect();
            let height = row_height(&lines);
            if self.space_left() < height {
                self.new_page();
                self.draw_row(&header_lines, col_w, header_h, true, false);
            }
            self.draw_row(&lines, col_w, height, false, index % 2 == 0);
        }

        self.y -= 8.0;
    }

    fn draw_row(
        &mut self,
        lines: &[Vec<String>],
        col_w: f32,
        height: f32,
        header: bool,
        shaded: bool,
    ) {
        let ncols = lines.len();
        let width = col_w * ncols as f32;
        let top = self.y;
        let bottom = top - height;

        if header {
            self.page_mut().push(Op::FillRect {
                x: MARGIN_LEFT,
                y: bottom,
                w: width,
                h: height,
                rgb: HEADER_BG,
            });
        } else if shaded {
            self.page_mut().push(Op::FillRect {
                x: MARGIN_LEFT,
                y: bottom,
                w: width,
                h: height,
                rgb: ROW_BG,
            });
        }

        let font = if header { Font::Bold } else { Font::Regular };
        let rgb = if header { HEADER_FG } else { INK };
        for (column, cell) in lines.iter().enumerate() {
            let x = MARGIN_LEFT + column as f32 * col_w + CELL_PAD_X;
            for (index, line) in cell.iter().enumerate() {
                let baseline = top - CELL_PAD_Y - TABLE_SIZE - index as f32 * TABLE_LEADING;
                self.text(x, baseline, font, TABLE_SIZE, rgb, line);
            }
        }

        self.page_mut().push(Op::StrokeRect {
            x: MARGIN_LEFT,
            y: bottom,
            w: width,
            h: height,
            rgb: GRID_COLOR,
        });
        for column in 1..ncols {
            let x = MARGIN_LEFT + column as f32 * col_w;
            self.page_mut().push(Op::VLine {
                x,
                y1: bottom,
                y2: top,
                rgb: GRID_COLOR,
            });
        }

        self.y = bottom;
    }

    fn finish(&mut self) -> Vec<Page> {
        let total = self.pages.len();
        for (index, page) in self.pages.iter_mut().enumerate() {
            page.push(Op::HLine {
                x1: MARGIN_LEFT,
                x2: MARGIN_LEFT + CONTENT_W,
                y: FOOTER_LINE_Y,
                rgb: RULE_COLOR,
            });
            let label = format!("Page {} / {}", index + 1, total);
            let width = fonts::text_width(&label, Font::Regular, FOOTER_SIZE);
            page.push(Op::Text(TextOp {
                x: (PAGE_W - width) / 2.0,
                y: FOOTER_BASELINE_Y,
                font: Font::Regular,
                size: FOOTER_SIZE,
                rgb: MUTED,
                literal: fonts::to_pdf_literal(&label),
            }));
        }
        std::mem::take(&mut self.pages)
    }
}

fn column_count(table: &PdfTable) -> usize {
    let mut count = table.headers.len();
    for row in &table.rows {
        count = count.max(row.len());
    }
    count
}

fn row_height(lines: &[Vec<String>]) -> f32 {
    let max_lines = lines.iter().map(Vec::len).max().unwrap_or(1).max(1);
    (max_lines as f32 * TABLE_LEADING + 2.0 * CELL_PAD_Y).max(MIN_ROW_H)
}

fn cell_lines(cell: &str, font: Font, width: f32) -> Vec<String> {
    let mut out = Vec::new();
    for part in cell.split('\n') {
        out.extend(wrap(part, font, TABLE_SIZE, width));
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Index du dernier caractere d'un prefixe qui tient dans `max_w` (borne incluse).
fn split_index(text: &str, font: Font, size: f32, max_w: f32) -> usize {
    let mut candidate = String::new();
    let mut best = 0usize;
    for c in text.chars() {
        candidate.push(c);
        if fonts::text_width(&candidate, font, size) > max_w && best > 0 {
            break;
        }
        best += c.len_utf8();
    }
    best
}

/// Decoupe un texte en lignes qui tiennent dans `max_w` points.
///
/// Un mot plus large que la colonne est coupe caractere par caractere
/// (jamais au milieu d'un caractere multi-octets).
fn wrap(text: &str, font: Font, size: f32, max_w: f32) -> Vec<String> {
    let max_w = max_w.max(8.0);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();

    for word in text.split_whitespace() {
        let mut rest = word;
        while !rest.is_empty() {
            let candidate = if current.is_empty() {
                rest.to_string()
            } else {
                format!("{current} {rest}")
            };
            if fonts::text_width(&candidate, font, size) <= max_w {
                current = candidate;
                rest = "";
            } else if current.is_empty() {
                let cut = split_index(rest, font, size, max_w);
                let cut = if cut == 0 { rest.len() } else { cut };
                lines.push(rest[..cut].to_string());
                rest = &rest[cut..];
            } else {
                lines.push(std::mem::take(&mut current));
            }
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
