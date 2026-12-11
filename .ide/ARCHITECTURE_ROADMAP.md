## Architecture — Moteur de layout auto-adaptatif pour `earnest-svg` (LayersSpec)

**Objectif** : rendre `render_layers` 100 % auto-adaptatif. L'API publique (`LayersSpec`, `LayerBand`, `LayerItem`, `create_svg`) reste **strictement inchangée** et purement sémantique. Tout le calcul géométrique est encapsulé dans un nouveau module interne `src/layout.rs` (std uniquement, zéro dépendance).

**État réel vérifié** : `crates/earnest-svg/src/` = `charts.rs`, `diagram.rs`, `infographic.rs` (580 lignes), `lib.rs` (200 lignes), `xml.rs`. `layout.rs` n'existe pas. `infographic.rs` contient déjà `wrap_text` (L47-75) et `est_width` (L77-79) à remplacer.

**Calibrage `MIN_CARD_W` (point utilisateur)** : le plus long nom de crate du workspace est `earnest-subagent-bus` (20 chars). En gras à 17 px avec `RATIO_BOLD=0.60` : `20 × 17 × 0.60 + 2 = 206 px`. Avec `CARD_PAD=18` (×2 = 36 px) la largeur utile serait 210−36 = 174 px < 206 px → **faux positif C5**. **Correction : `MIN_CARD_W = 260.0`** (utile = 224 px > 206 px, marge 18 px). Vérifié : `earnest-subagent-bus` tient sur une ligne sans wrap.

**Contrats scellés** : C1 (métrique texte), C2 (flex-wrap + calibrage), C3 (anti-collision titre/badge), C4 (hauteur bottom-up + viewBox), C5 (sonde géométrique 6/5/4/4/11), C6 (zéro dep + clippy -D warnings).

---

## Étape 1 — Créer `crates/earnest-svg/src/layout.rs`

Nouveau fichier, **std uniquement**, aucune dépendance. Contenu exact :

```rust
//! Métrique de texte interne et découpage multi-lignes (std uniquement).
//! Aucune de ces fonctions n'est exposée hors du crate.

/// Ratio conservatif largeur/caractère pour police sans-serif.
const RATIO_REGULAR: f32 = 0.54;
const RATIO_BOLD: f32 = 0.60;
/// Marge de sécurité additive (px) pour absorber les glyphes larges (W, M, @).
const SAFETY_MARGIN: f32 = 2.0;

/// Estime la largeur en pixels d'un texte rendu en sans-serif.
/// Conservateur : surestime légèrement pour éviter tout débordement.
pub(crate) fn estimate_text_width(text: &str, font_size: f32, bold: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let ratio = if bold { RATIO_BOLD } else { RATIO_REGULAR };
    let n = text.chars().count() as f32;
    n * font_size * ratio + SAFETY_MARGIN
}

/// Découpe `text` au mot près pour que chaque ligne respecte `max_width`.
/// - Un mot seul plus large que `max_width` reste seul sur sa ligne (jamais coupé).
/// - Retourne au moins un élément (chaîne vide si `text` est vide).
/// - La concaténation des lignes avec un espace restitue le texte normalisé.
pub(crate) fn wrap_text(text: &str, max_width: f32, font_size: f32, bold: bool) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![String::new()];
    }
    let limit = max_width.max(font_size);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in trimmed.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if estimate_text_width(&candidate, font_size, bold) <= limit || current.is_empty() {
            current = candidate;
        } else {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_and_wrap_respect_max_width() {
        assert_eq!(estimate_text_width("", 14.0, false), 0.0);
        let a = estimate_text_width("abc", 14.0, false);
        let b = estimate_text_width("abcdef", 14.0, false);
        assert!(b > a && a > 0.0);
        assert!(estimate_text_width("abc", 14.0, true) > estimate_text_width("abc", 14.0, false));

        let text = "Gestionnaire de tâches asynchrones avec réveil réactif mpsc";
        let max_w = 180.0;
        let lines = wrap_text(text, max_w, 13.5, false);
        assert!(!lines.is_empty());
        for line in &lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.len() > 1 {
                assert!(
                    estimate_text_width(line, 13.5, false) <= max_w + 0.01,
                    "ligne trop large: {line:?}"
                );
            }
        }
        assert_eq!(lines.join(" "), text);
        assert_eq!(wrap_text("", 100.0, 12.0, false), vec![String::new()]);
        let long = "Supercalifragilisticexpialidocious";
        assert_eq!(wrap_text(long, 20.0, 12.0, false), vec![long.to_string()]);
    }

    #[test]
    fn longest_crate_name_fits_min_card_width() {
        // Calibrage MIN_CARD_W : le plus long nom de crate du workspace
        // (earnest-subagent-bus, 20 chars) doit tenir en gras 17px dans la
        // largeur utile d'une carte minimale (260 - 2*18 = 224 px).
        let w = estimate_text_width("earnest-subagent-bus", 17.0, true);
        assert!(w <= 224.0, "earnest-subagent-bus = {w} px > 224 px utile");
    }
}
```

## Étape 2 — Déclarer le module dans `crates/earnest-svg/src/lib.rs`

Modifier **uniquement** le bloc `mod` (lignes 4-7). Remplacer :

```rust
mod charts;
mod diagram;
mod infographic;
pub mod xml;
```

par :

```rust
mod charts;
mod diagram;
mod infographic;
mod layout;
pub mod xml;
```

**Ne rien changer d'autre** dans `lib.rs`.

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

## Étape 4 — Sonde géométrique `crates/earnest-svg/tests/layers_geometry.rs`

Nouveau fichier d'intégration. Reproduit la matrice 6/5/4/4/11 **sans aucun indice géométrique** :

```rust
//! Sonde géométrique : vérifie mathématiquement que le rendu `Layers` est
//! auto-adaptatif (aucun débordement, aucun chevauchement) sur une matrice
//! dense de 30 crates réparties en bandes de 6, 5, 4, 4 et 11 items.

use earnest_svg::{create_svg, LayerBand, LayerItem, LayersSpec, SvgContent, SvgSpec, SvgTheme};

fn item(title: &str, badge: Option<&str>, description: Option<&str>) -> LayerItem {
    LayerItem {
        title: title.into(),
        badge: badge.map(Into::into),
        description: description.map(Into::into),
    }
}

fn dense_spec() -> LayersSpec {
    LayersSpec {
        title: Some("30 crates".into()),
        subtitle: Some("Matrice dense".into()),
        kicker: None,
        bands: vec![
            LayerBand {
                name: "Fondations".into(),
                badge: Some("6".into()),
                accent: Some("navy".into()),
                items: vec![
                    item("earnest-subagent-bus", Some("stable"), Some("Bus de messages inter-agents.")),
                    item("kv-wal-engine", Some("stable"), Some("Journal WAL persistant.")),
                    item("lockfree-ring", Some("stable"), Some("File circulaire sans verrou.")),
                    item("symbol-index", Some("stable"), Some("Index de symboles rapide.")),
                    item("json-repair", Some("stable"), Some("Réparation JSON tolérante.")),
                    item("expr-eval", Some("stable"), Some("Évaluateur d'expressions.")),
                ],
            },
            LayerBand {
                name: "Primitives".into(),
                badge: Some("5".into()),
                accent: Some("teal".into()),
                items: vec![
                    item("atomic-patch", Some("stable"), Some("Patchs atomiques.")),
                    item("glob-ignore", Some("stable"), Some("Filtrage gitignore.")),
                    item("shell-guard", Some("stable"), Some("Garde-fou shell.")),
                    item("tool-guard", Some("stable"), Some("Garde-fou outils.")),
                    item("retry-budget", Some("stable"), Some("Budget de tentatives.")),
                ],
            },
            LayerBand {
                name: "Moteurs".into(),
                badge: Some("4".into()),
                accent: Some("amber".into()),
                items: vec![
                    item("context-trimmer", Some("stable"), Some("Compression de contexte.")),
                    item("token-compactor", Some("stable"), Some("Compactage de tokens.")),
                    item("stream-cleaner", Some("stable"), Some("Nettoyage de flux.")),
                    item("loop-detector", Some("stable"), Some("Détection de boucles.")),
                ],
            },
            LayerBand {
                name: "Services".into(),
                badge: Some("4".into()),
                accent: Some("red".into()),
                items: vec![
                    item("earnest-db", Some("stable"), Some("Base de données.")),
                    item("earnest-browser", Some("stable"), Some("Navigateur headless.")),
                    item("web-reader", Some("stable"), Some("Lecteur web.")),
                    item("earnest-pdf", Some("stable"), Some("Génération PDF.")),
                ],
            },
            LayerBand {
                name: "Applications".into(),
                badge: Some("11".into()),
                accent: Some("gold".into()),
                items: vec![
                    item("app-chat", Some("beta"), Some("Conversation.")),
                    item("app-docs", Some("beta"), Some("Documentation.")),
                    item("app-rates", Some("beta"), Some("Taux et devises.")),
                    item("app-crm", Some("beta"), Some("Relation client.")),
                    item("app-erp", Some("beta"), Some("Gestion entreprise.")),
                    item("app-bi", Some("beta"), Some("Tableaux de bord.")),
                    item("app-mobile", Some("beta"), Some("Client mobile.")),
                    item("app-api", Some("beta"), Some("API publique.")),
                    item("app-web", Some("beta"), Some("Portail web.")),
                    item("app-admin", Some("beta"), Some("Console admin.")),
                    item("app-billing", Some("beta"), Some("Facturation.")),
                ],
            },
        ],
    }
}

fn attr(line: &str, name: &str) -> Option<f64> {
    let pat = format!("{name}=\"");
    line.split(&pat).nth(1)?.split('"').next()?.parse().ok()
}

#[test]
fn dense_layers_matrix_has_no_overflow_no_overlap() {
    let spec = SvgSpec {
        title: Some("30 crates".into()),
        subtitle: Some("Matrice dense".into()),
        theme: SvgTheme::Editorial,
        content: SvgContent::Layers(dense_spec()),
    };
    let svg = create_svg(&spec).expect("rendu OK");

    let mut cards: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut bands: Vec<(f64, f64, f64, f64)> = Vec::new();
    for line in svg.lines() {
        if line.contains(r#"rx="7""#) {
            if let (Some(x), Some(y), Some(w), Some(h)) =
                (attr(line, "x"), attr(line, "y"), attr(line, "width"), attr(line, "height"))
            {
                cards.push((x, y, w, h));
            }
        } else if line.contains(r#"rx="10""#) {
            if let (Some(x), Some(y), Some(w), Some(h)) =
                (attr(line, "x"), attr(line, "y"), attr(line, "width"), attr(line, "height"))
            {
                bands.push((x, y, w, h));
            }
        }
    }
    assert_eq!(cards.len(), 30, "30 cartes attendues, trouvé {}", cards.len());
    assert_eq!(bands.len(), 5, "5 bandes attendues, trouvé {}", bands.len());

    for i in 0..cards.len() {
        for j in (i + 1)..cards.len() {
            let (ax, ay, aw, ah) = cards[i];
            let (bx, by, bw, bh) = cards[j];
            let overlap = ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah;
            assert!(!overlap, "cartes {i} et {j} se chevauchent: {:?} vs {:?}", cards[i], cards[j]);
        }
    }

    for (ci, &(cx, cy, cw, ch)) in cards.iter().enumerate() {
        let inside = bands.iter().any(|&(bx, by, bw, bh)| {
            cx >= bx - 0.5 && cy >= by - 0.5 && cx + cw <= bx + bw + 0.5 && cy + ch <= by + bh + 0.5
        });
        assert!(inside, "carte {ci} ({cx},{cy},{cw},{ch}) hors de toute bande");
    }

    let mut title_boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut badge_boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    for line in svg.lines() {
        if line.contains("<text") && line.contains("font-size=\"17\"") {
            let x = attr(line, "x").unwrap_or(0.0);
            let y = attr(line, "y").unwrap_or(0.0);
            let content = line.split('>').nth(1).and_then(|s| s.split('<').next()).unwrap_or("");
            let w = content.chars().count() as f64 * 17.0 * 0.60 + 2.0;
            title_boxes.push((x, y - 17.0, w, 21.0));
        } else if line.contains(r#"rx="11""#) {
            if let (Some(x), Some(y), Some(w)) = (attr(line, "x"), attr(line, "y"), attr(line, "width")) {
                badge_boxes.push((x, y, w, 22.0));
            }
        }
    }
    for (ti, &(tx, ty, tw, th)) in title_boxes.iter().enumerate() {
        let in_card = cards.iter().any(|&(cx, cy, cw, ch)| {
            tx >= cx - 0.5 && tx + tw <= cx + cw + 0.5 && ty >= cy - 0.5 && ty + th <= cy + ch + 0.5
        });
        assert!(in_card, "titre {ti} déborde de sa carte: ({tx},{ty},{tw},{th})");
        for (bi, &(bx, by, bw, bh)) in badge_boxes.iter().enumerate() {
            let overlap = tx < bx + bw && bx < tx + tw && ty < by + bh && by < ty + th;
            assert!(!overlap, "badge {bi} chevauche titre {ti}: {:?} vs {:?}", (bx, by, bw, bh), (tx, ty, tw, th));
        }
    }
}
```

## Étape 5 — Vérification (commandes exactes, dans l'ordre)

```bash
cargo test -p earnest-svg
cargo clippy -p earnest-svg --all-targets -- -D warnings
```

Attendu : tous les tests verts (dont `layout::tests::estimate_and_wrap_respect_max_width`, `layout::tests::longest_crate_name_fits_min_card_width`, `layers_geometry::dense_layers_matrix_has_no_overflow_no_overlap`) et clippy exit 0.

**Pièges connus** :
- `estimate_text_width` retourne `f32`, `wrap_text` prend `f32` : caster explicitement `as f32` / `as f64` aux frontières (les constantes de `infographic.rs` sont `f64`).
- Ne PAS réintroduire `est_width` ni l'ancien `wrap_text` : supprimer les deux fonctions (L47-79) sinon `clippy::dead_code` en `-D warnings`.
- `draw_card` reste utilisé par `render_timeline` et `render_kpi_grid` : ne pas le supprimer, seulement retirer ses appels dans `render_layers`.
- **`MIN_CARD_W = 260.0`** (et non 210) : calibré sur `earnest-subagent-bus` (20 chars gras 17px = 206 px) + padding 36 px + marge 18 px. Le test `longest_crate_name_fits_min_card_width` verrouille ce calibrage.
- Le test `badge_never_overlaps_title` suppose que le badge bascule sous le titre pour un titre long : vérifier que `MIN_CARD_W` (260) rend bien `title_w + badge_w + 12 > inner_w` pour le titre de test.
- `RowLayout.items` doit stocker l'index **global** de l'item dans `band.items` (offset cumulé du chunk), pas l'index local, pour retrouver `&band.items[idx]` au rendu.

**Note** : la régénération du schéma dans `Earnest_doc_rates` est hors périmètre de cette étape (dossier absent du workspace) — à traiter après validation, une fois le chemin fourni.