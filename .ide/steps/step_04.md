## Étape 3 — Refondre `render_layers` dans `crates/earnest-svg/src/infographic.rs`

### 3.a — Imports et constantes (lignes 5-10)

Remplacer :
```rust
use std::fmt::Write;
use crate::xml::{escape_xml, palette, SvgTheme};
use crate::{KpiGridSpec, LayersSpec, TimelineSpec};

const W: f64 = 1200.0;
const MARGIN_X: f64 = 64.0;
```
par :
```rust
use std::fmt::Write;
use crate::layout::{estimate_text_width, wrap_text};
use crate::xml::{escape_xml, palette, SvgTheme};
use crate::{KpiGridSpec, LayersSpec, TimelineSpec};

const W: f64 = 1200.0;
const MARGIN_X: f64 = 64.0;
/// Largeur minimale d'une carte de couche (px) — pilote le flex-wrap.
/// Calibrée sur `earnest-subagent-bus` (20 chars, gras 17px ≈ 206 px)
/// + padding 2×18 px = 242 px, arrondi à 260 px pour marge de sécurité.
const MIN_CARD_W: f64 = 260.0;
/// Gouttière horizontale entre cartes (px).
const CARD_GAP: f64 = 14.0;
/// Padding interne d'une carte (px).
const CARD_PAD: f64 = 18.0;
/// Gouttière verticale entre rangées d'une même bande (px).
const ROW_GAP: f64 = 12.0;
```

### 3.b — Supprimer les anciennes fonctions `wrap_text` (L47-75) et `est_width` (L77-79)

Les supprimer intégralement. Adapter les appels restants dans `draw_card` :
- `est_width(n, 13.0, true)` → `estimate_text_width(n, 13.0, true) as f64`
- `est_width(tg, 11.5, true)` → `estimate_text_width(tg, 11.5, true) as f64`
- `est_width(label, 11.5, true)` dans `draw_pill` → `estimate_text_width(label, 11.5, true) as f64`
- `wrap_text(title, avail_title.max(80.0), 17.0, true)` → `wrap_text(title, avail_title.max(80.0) as f32, 17.0, true)`
- `wrap_text(body, body_w, 13.5, false)` → `wrap_text(body, body_w as f32, 13.5, false)`

### 3.c — Nouvelle fonction `measure_card` (avant `draw_card`)

```rust
/// Mesures intrinsèques d'une carte de couche, calculées sans aucune
/// coordonnée fournie par l'appelant.
struct CardMetrics {
    title_lines: Vec<String>,
    badge_on_own_line: bool,
    body_lines: Vec<String>,
    height: f64,
}

fn measure_card(item: &LayerItem, card_w: f64) -> CardMetrics {
    let inner_w = card_w - 2.0 * CARD_PAD;
    let title = item.title.trim();
    let badge = item.badge.as_deref().map(str::trim).filter(|s| !s.is_empty());

    // (3) Anti-collision titre/badge : bascule le badge sous le titre si
    // title_w + badge_w + gap > inner_w.
    let title_w = estimate_text_width(title, 17.0, true) as f64;
    let badge_w = badge.map(|b| estimate_text_width(b, 11.5, true) as f64 + 16.0).unwrap_or(0.0);
    let badge_on_own_line = badge.is_some() && title_w + badge_w + 12.0 > inner_w;

    // (1) Découpage multi-lignes au mot près.
    let title_avail = if badge_on_own_line { inner_w } else { (inner_w - badge_w - 12.0).max(80.0) };
    let title_lines = wrap_text(title, title_avail as f32, 17.0, true);
    let body_lines = item
        .description
        .as_deref()
        .map(|d| wrap_text(d, inner_w as f32, 13.5, false))
        .unwrap_or_default();

    // (4) Hauteur bottom-up.
    let mut h = CARD_PAD;
    h += title_lines.len() as f64 * 21.0;
    if badge_on_own_line {
        h += 6.0 + 22.0;
    }
    if !body_lines.is_empty() {
        h += 6.0 + body_lines.len() as f64 * 18.0;
    }
    h += CARD_PAD;

    CardMetrics { title_lines, badge_on_own_line, body_lines, height: h }
}
```

### 3.d — Nouvelle fonction `draw_card_measured` (avant `draw_card`)

```rust
fn draw_card_measured(
    buf: &mut String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    item: &LayerItem,
    accent: &AccentPair,
    pal: &crate::xml::Palette,
    m: &CardMetrics,
) {
    let _ = writeln!(
        buf,
        r#"  <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="7" fill="{}" stroke="{}" stroke-width="1"/>"#,
        pal.card, pal.border
    );
    let _ = writeln!(
        buf,
        r#"  <rect x="{x:.1}" y="{y:.1}" width="4" height="{h:.1}" rx="2" fill="{}"/>"#,
        accent.fg
    );

    let mut cy = y + CARD_PAD + 15.0;
    let badge = item.badge.as_deref().map(str::trim).filter(|s| !s.is_empty());

    // Titre (multi-lignes).
    for line in &m.title_lines {
        let _ = writeln!(
            buf,
            r#"  <text x="{:.1}" y="{cy:.1}" font-size="17" font-weight="700" fill="{}">{}</text>"#,
            x + CARD_PAD, pal.text, escape_xml(line)
        );
        cy += 21.0;
    }

    // Badge : soit à droite du titre (1re ligne), soit sur sa propre ligne.
    if let Some(b) = badge {
        let bw = estimate_text_width(b, 11.5, true) as f64 + 16.0;
        let (bx, by) = if m.badge_on_own_line {
            (x + CARD_PAD, cy + 2.0)
        } else {
            (x + w - CARD_PAD - bw, y + CARD_PAD + 2.0)
        };
        let _ = writeln!(
            buf,
            r#"  <rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="22" rx="11" fill="{}"/>"#,
            accent.bg
        );
        let _ = writeln!(
            buf,
            r#"  <text x="{:.1}" y="{:.1}" font-size="11.5" font-weight="700" fill="{}">{}</text>"#,
            bx + 8.0, by + 15.0, accent.fg, escape_xml(b)
        );
        if m.badge_on_own_line {
            cy += 6.0 + 22.0;
        }
    }

    // Description wrappée.
    if !m.body_lines.is_empty() {
        cy += 6.0;
        for line in &m.body_lines {
            let _ = writeln!(
                buf,
                r#"  <text x="{:.1}" y="{cy:.1}" font-size="13.5" fill="{}">{}</text>"#,
                x + CARD_PAD, pal.muted, escape_xml(line)
            );
            cy += 18.0;
        }
    }
}
```

### 3.e — Nouvelle fonction `render_layers` (remplace l'actuelle)

```rust
pub(crate) fn render_layers(spec: &LayersSpec, theme: SvgTheme) -> String {
    let pal = palette(theme);
    let mut buf = String::new();

    // (2) Flex-wrap : capacité par rangée déduite de W et MIN_CARD_W.
    let usable_w = W - 2.0 * MARGIN_X;
    let per_row = (((usable_w + CARD_GAP) / (MIN_CARD_W + CARD_GAP)).floor() as usize).max(1);
    let card_w = (usable_w - (per_row as f64 - 1.0) * CARD_GAP) / per_row as f64;

    // Pré-mesure de toutes les cartes pour calculer les hauteurs.
    struct RowLayout {
        items: Vec<(usize, CardMetrics)>,
        height: f64,
    }
    struct BandLayout {
        band_idx: usize,
        rows: Vec<RowLayout>,
        height: f64,
    }

    let mut bands_layout: Vec<BandLayout> = Vec::new();
    for (bi, band) in spec.bands.iter().enumerate() {
        let mut rows: Vec<RowLayout> = Vec::new();
        for chunk in band.items.chunks(per_row) {
            let mut items = Vec::new();
            let mut row_h: f64 = 0.0;
            for (ii, item) in chunk.iter().enumerate() {
                let m = measure_card(item, card_w);
                row_h = row_h.max(m.height);
                items.push((ii, m));
            }
            rows.push(RowLayout { items, height: row_h });
        }
        let mut band_h = 44.0; // en-tête de bande
        for r in &rows {
            band_h += r.height + ROW_GAP;
        }
        band_h += 8.0;
        bands_layout.push(BandLayout { band_idx: bi, rows, height: band_h });
    }

    // (4) Hauteur totale bottom-up.
    let header_h = 120.0;
    let footer_h = 40.0;
    let bands_total: f64 = bands_layout.iter().map(|b| b.height).sum::<f64>()
        + (bands_layout.len().saturating_sub(1) as f64) * 18.0;
    let total_h = header_h + bands_total + footer_h;

    // En-tête éditorial (réutilise l'existant).
    let _ = write_editorial_header(&mut buf, total_h, spec.title.as_deref(), spec.subtitle.as_deref(), spec.kicker.as_deref(), theme);

    // Rendu des bandes.
    let mut y = header_h;
    for bl in &bands_layout {
        let band = &spec.bands[bl.band_idx];
        let accent = resolve_accent(band.accent.as_deref(), theme, bl.band_idx);
        let _ = writeln!(
            buf,
            r#"  <rect x="{MARGIN_X:.1}" y="{y:.1}" width="{usable_w:.1}" height="{:.1}" rx="10" fill="{}" stroke="{}" stroke-width="1"/>"#,
            bl.height, pal.card, pal.border
        );
        // En-tête de bande : nom + badge.
        let _ = writeln!(
            buf,
            r#"  <text x="{:.1}" y="{:.1}" font-size="14" font-weight="700" fill="{}">{}</text>"#,
            MARGIN_X + 18.0, y + 26.0, accent.fg, escape_xml(&band.name)
        );
        if let Some(b) = band.badge.as_deref().filter(|s| !s.trim().is_empty()) {
            let bw = estimate_text_width(b, 11.5, true) as f64 + 16.0;
            let bx = MARGIN_X + usable_w - 18.0 - bw;
            let _ = writeln!(
                buf,
                r#"  <rect x="{bx:.1}" y="{:.1}" width="{bw:.1}" height="22" rx="11" fill="{}"/>"#,
                y + 10.0, accent.bg
            );
            let _ = writeln!(
                buf,
                r#"  <text x="{:.1}" y="{:.1}" font-size="11.5" font-weight="700" fill="{}">{}</text>"#,
                bx + 8.0, y + 25.0, accent.fg, escape_xml(b)
            );
        }
        // Rangées de cartes.
        let mut ry = y + 44.0;
        for row in &bl.rows {
            for (ii, m) in &row.items {
                let cx = MARGIN_X + 18.0 + (*ii as f64) * (card_w + CARD_GAP);
                draw_card_measured(&mut buf, cx, ry, card_w, row.height, &band.items[/* idx */], &accent, &pal, m);
            }
            ry += row.height + ROW_GAP;
        }
        y += bl.height + 18.0;
    }

    // Pied de page.
    let _ = writeln!(
        buf,
        r#"  <text x="{MARGIN_X:.1}" y="{:.1}" font-size="11" fill="{}">Earnest — {}</text>"#,
        total_h - 16.0, pal.muted, escape_xml(spec.title.as_deref().unwrap_or("Architecture"))
    );
    buf.push_str("</svg>\n");
    buf
}
```

**Note d'implémentation** : `RowLayout.items` doit stocker l'index global de l'item dans `band.items` (pas l'index dans le chunk) pour retrouver `&band.items[idx]`. Utiliser `for (ii, item) in chunk.iter().enumerate()` avec `let global_idx = row_start + ii;` où `row_start` est l'offset cumulé du chunk.

