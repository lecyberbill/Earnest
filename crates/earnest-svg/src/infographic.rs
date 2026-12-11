//! Rendu d'infographies éditoriales SVG (frises, grilles KPI, couches d'architecture)
//! inspiré de `COREM_infographies/_src/lib.py` : entêtes typographiques, cartes à filet d'accent,
//! pilules de statut, flèches directionnelles et pied de page source.

use std::fmt::Write;
use crate::layout::{estimate_text_width, wrap_text};
use crate::xml::{escape_xml, palette, SvgTheme};
use crate::{KpiGridSpec, LayersSpec, TimelineSpec};

const W: f64 = 1200.0;
const MARGIN_X: f64 = 64.0;

/// Largeur minimale interne d'une carte de couche. Calibrée pour que le plus
/// long nom de crate du workspace (`earnest-subagent-bus`, 20 caractères en
/// gras 17 px ≈ 206 px) tienne sur une seule ligne dans la largeur utile
/// (260 - 2 * 18 = 224 px).
const MIN_CARD_W: f64 = 260.0;
/// Espacement horizontal entre deux cartes d'une même rangée.
const CARD_GAP: f64 = 14.0;
/// Marge intérieure d'une carte.
const CARD_PAD: f64 = 18.0;
/// Espacement vertical entre deux rangées d'une même bande.
const ROW_GAP: f64 = 12.0;
/// Espacement vertical entre deux bandes.
const BAND_GAP: f64 = 28.0;
/// Gouttière intérieure gauche/droite d'une bande de couches.
const BAND_PAD: f64 = 18.0;
/// Hauteur de l'en-tête (nom + badge) d'une bande de couches.
const BAND_HEADER_H: f64 = 44.0;

struct AccentPair {
    fg: &'static str,
    bg: &'static str,
}

fn resolve_accent(name: Option<&str>, theme: SvgTheme, fallback_idx: usize) -> AccentPair {
    let key = name.unwrap_or("").trim().to_ascii_lowercase();
    match key.as_str() {
        "navy" | "blue" | "bleu" => AccentPair { fg: "#0B3455", bg: "#E6EEF6" },
        "teal" | "cyan" | "green" | "vert" => AccentPair { fg: "#0E7C7B", bg: "#E3F1F0" },
        "amber" | "orange" => AccentPair { fg: "#A9631A", bg: "#FBF0E1" },
        "red" | "rouge" => AccentPair { fg: "#A32323", bg: "#FAEBEB" },
        "gold" | "jaune" | "yellow" => AccentPair { fg: "#B8902A", bg: "#F8F1DC" },
        _ => {
            if matches!(theme, SvgTheme::Dark) {
                match fallback_idx % 5 {
                    0 => AccentPair { fg: "#38BDF8", bg: "#172554" },
                    1 => AccentPair { fg: "#34D399", bg: "#064E3B" },
                    2 => AccentPair { fg: "#FBBF24", bg: "#451A03" },
                    3 => AccentPair { fg: "#A78BFA", bg: "#2E1065" },
                    _ => AccentPair { fg: "#FB7185", bg: "#4C0519" },
                }
            } else {
                match fallback_idx % 5 {
                    0 => AccentPair { fg: "#0B3455", bg: "#E6EEF6" },
                    1 => AccentPair { fg: "#0E7C7B", bg: "#E3F1F0" },
                    2 => AccentPair { fg: "#A9631A", bg: "#FBF0E1" },
                    3 => AccentPair { fg: "#A32323", bg: "#FAEBEB" },
                    _ => AccentPair { fg: "#B8902A", bg: "#F8F1DC" },
                }
            }
        }
    }
}


fn write_editorial_header(
    buf: &mut String,
    height: f64,
    title: Option<&str>,
    subtitle: Option<&str>,
    kicker: Option<&str>,
    theme: SvgTheme,
) -> f64 {
    let pal = palette(theme);
    let accent = if matches!(theme, SvgTheme::Dark) { "#38BDF8" } else { "#0B3455" };
    let t = title.unwrap_or("Infographie");
    let _ = writeln!(
        buf,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W:.0} {height:.0}" width="{W:.0}" height="{height:.0}" font-family="Segoe UI, system-ui, -apple-system, sans-serif">"#
    );
    let _ = writeln!(buf, "  <title>{}</title>", escape_xml(t));
    let _ = writeln!(
        buf,
        r#"  <rect x="0" y="0" width="{W:.0}" height="{height:.0}" fill="{}"/>"#,
        pal.bg
    );
    let _ = writeln!(
        buf,
        r#"  <rect x="0" y="0" width="{W:.0}" height="6" fill="{accent}"/>"#
    );

    let mut y = 44.0;
    if let Some(k) = kicker.filter(|s| !s.trim().is_empty()) {
        let _ = writeln!(
            buf,
            r#"  <text x="{MARGIN_X:.1}" y="{y:.1}" font-size="12" font-weight="700" letter-spacing="1.4" fill="{}">{}</text>"#,
            pal.muted,
            escape_xml(&k.to_uppercase())
        );
        y += 38.0;
    } else {
        y += 14.0;
    }

    let _ = writeln!(
        buf,
        r#"  <text x="{MARGIN_X:.1}" y="{y:.1}" font-size="32" font-weight="700" fill="{}">{}</text>"#,
        pal.text,
        escape_xml(t)
    );
    y += 28.0;

    if let Some(sub) = subtitle.filter(|s| !s.trim().is_empty()) {
        let _ = writeln!(
            buf,
            r#"  <text x="{MARGIN_X:.1}" y="{y:.1}" font-size="16" fill="{}">{}</text>"#,
            pal.muted,
            escape_xml(sub)
        );
        y += 22.0;
    }

    let _ = writeln!(
        buf,
        r#"  <line x1="{MARGIN_X:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-width="1"/>"#,
        W - MARGIN_X,
        pal.grid
    );
    y + 28.0
}

fn write_editorial_footer(buf: &mut String, height: f64, footer: Option<&str>, theme: SvgTheme) {
    let pal = palette(theme);
    let fy = height - 42.0;
    let _ = writeln!(
        buf,
        r#"  <line x1="{MARGIN_X:.1}" y1="{fy:.1}" x2="{:.1}" y2="{fy:.1}" stroke="{}" stroke-width="1"/>"#,
        W - MARGIN_X,
        pal.grid
    );
    let left = footer.unwrap_or("Infographie générée nativement par Earnest");
    let _ = writeln!(
        buf,
        r#"  <text x="{MARGIN_X:.1}" y="{:.1}" font-size="11.5" fill="{}">{}</text>"#,
        height - 18.0,
        pal.muted,
        escape_xml(left)
    );
    let _ = writeln!(
        buf,
        r#"  <text x="{:.1}" y="{:.1}" font-size="11.5" text-anchor="end" fill="{}">Earnest SVG</text>"#,
        W - MARGIN_X,
        height - 18.0,
        pal.muted
    );
    let _ = writeln!(buf, "</svg>");
}

fn draw_pill(buf: &mut String, x_right: f64, y: f64, label: &str, pair: &AccentPair) {
    let pw = estimate_text_width(label, 11.5, true) + 22.0;
    let px = x_right - pw;
    let _ = writeln!(
        buf,
        r#"  <rect x="{px:.1}" y="{y:.1}" width="{pw:.1}" height="22" rx="11" fill="{}"/>"#,
        pair.bg
    );
    let _ = writeln!(
        buf,
        r#"  <text x="{:.1}" y="{:.1}" font-size="11.5" font-weight="700" text-anchor="middle" fill="{}">{}</text>"#,
        px + pw / 2.0,
        y + 15.0,
        pair.fg,
        escape_xml(label)
    );
}

/// Contenu sémantique d'une carte à dessiner (évite une signature pléthorique).
struct CardContent<'a> {
    num: Option<&'a str>,
    hero: Option<&'a str>,
    title: &'a str,
    body: &'a str,
    tag: Option<&'a str>,
}

/// Rectangle d'une carte, calculé en amont par le moteur de layout.
struct CardBox {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn draw_card(
    buf: &mut String,
    rect: &CardBox,
    content: &CardContent<'_>,
    pair: &AccentPair,
    theme: SvgTheme,
) {
    let CardBox { x, y, w, h } = *rect;
    let CardContent {
        num,
        hero,
        title,
        body,
        tag,
    } = *content;
    let pal = palette(theme);
    let fill = if matches!(theme, SvgTheme::Editorial) { "#FFFFFF" } else { pal.card };
    let _ = writeln!(
        buf,
        r#"  <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="7" fill="{fill}" stroke="{}" stroke-width="1"/>"#,
        pal.grid
    );
    let _ = writeln!(
        buf,
        r#"  <rect x="{x:.1}" y="{y:.1}" width="4" height="{h:.1}" rx="2" fill="{}"/>"#,
        pair.fg
    );

    let pad = 18.0;
    let mut tx = x + pad;
    let mut ty = y + pad + 14.0;
    if let Some(n) = num.filter(|s| !s.trim().is_empty()) {
        let _ = writeln!(
            buf,
            r#"  <text x="{tx:.1}" y="{ty:.1}" font-size="13" font-weight="700" fill="{}">{}</text>"#,
            pair.fg,
            escape_xml(n)
        );
        tx += estimate_text_width(n, 13.0, true) + 10.0;
    }

    let mut avail_title = x + w - pad - tx;
    if let Some(tg) = tag.filter(|s| !s.trim().is_empty()) {
        draw_pill(buf, x + w - pad, y + pad - 3.0, tg, pair);
        avail_title -= estimate_text_width(tg, 11.5, true) + 30.0;
    }

    if let Some(v) = hero.filter(|s| !s.trim().is_empty()) {
        ty += 12.0;
        let _ = writeln!(
            buf,
            r#"  <text x="{tx:.1}" y="{ty:.1}" font-size="28" font-weight="700" fill="{}">{}</text>"#,
            pair.fg,
            escape_xml(v)
        );
        ty += 24.0;
    }

    for line in wrap_text(title, avail_title.max(80.0), 17.0, true).into_iter().take(2) {
        let _ = writeln!(
            buf,
            r#"  <text x="{tx:.1}" y="{ty:.1}" font-size="17" font-weight="700" fill="{}">{}</text>"#,
            pal.text,
            escape_xml(&line)
        );
        ty += 21.0;
    }

    if !body.trim().is_empty() {
        ty += 4.0;
        let body_w = (x + w - pad - tx).max(80.0);
        for line in wrap_text(body, body_w, 13.5, false).into_iter().take(4) {
            let _ = writeln!(
                buf,
                r#"  <text x="{tx:.1}" y="{ty:.1}" font-size="13.5" fill="{}">{}</text>"#,
                pal.muted,
                escape_xml(&line)
            );
            ty += 19.0;
        }
    }
}

/// Frise chronologique verticale propre avec colonne de dates, nœuds reliés et cartes à accent.
pub fn render_timeline(
    spec: &TimelineSpec,
    title: Option<&str>,
    subtitle: Option<&str>,
    theme: SvgTheme,
) -> Result<String, String> {
    if spec.events.is_empty() {
        return Err("timeline : 'events' ne peut pas être vide".to_string());
    }
    let row_h = 112.0;
    let total_h = (220.0 + spec.events.len() as f64 * row_h).max(460.0);
    let mut buf = String::with_capacity(4096);
    let mut y = write_editorial_header(
        &mut buf,
        total_h,
        title,
        subtitle,
        spec.kicker.as_deref(),
        theme,
    );

    let pal = palette(theme);
    let spine_x = MARGIN_X + 180.0;
    let first_cy = y + 36.0;
    let last_cy = y + (spec.events.len() as f64 - 1.0) * row_h + 36.0;
    if spec.events.len() > 1 {
        let _ = writeln!(
            buf,
            r#"  <line x1="{spine_x:.1}" y1="{first_cy:.1}" x2="{spine_x:.1}" y2="{last_cy:.1}" stroke="{}" stroke-width="2.5"/>"#,
            pal.grid
        );
    }

    let card_x = spine_x + 36.0;
    let card_w = W - MARGIN_X - card_x;
    for (idx, ev) in spec.events.iter().enumerate() {
        let pair = resolve_accent(ev.accent.as_deref(), theme, idx);
        let cy = y + 36.0;
        let _ = writeln!(
            buf,
            r#"  <text x="{:.1}" y="{:.1}" font-size="14" font-weight="700" text-anchor="end" fill="{}">{}</text>"#,
            spine_x - 22.0,
            cy + 5.0,
            pair.fg,
            escape_xml(&ev.date)
        );
        let _ = writeln!(
            buf,
            r#"  <circle cx="{spine_x:.1}" cy="{cy:.1}" r="11" fill="{}" stroke="{}" stroke-width="3"/>"#,
            pair.fg, pal.bg
        );
        let num = format!("{:02}", idx + 1);
        draw_card(
            &mut buf,
            &CardBox {
                x: card_x,
                y,
                w: card_w,
                h: row_h - 14.0,
            },
            &CardContent {
                num: Some(&num),
                hero: None,
                title: &ev.title,
                body: ev.body.as_deref().unwrap_or(""),
                tag: ev.tag.as_deref(),
            },
            &pair,
            theme,
        );
        y += row_h;
    }

    write_editorial_footer(&mut buf, total_h, spec.footer.as_deref(), theme);
    Ok(buf)
}

/// Grille de cartes KPI / chiffres clés en 2 ou 3 colonnes.
pub fn render_kpi_grid(
    spec: &KpiGridSpec,
    title: Option<&str>,
    subtitle: Option<&str>,
    theme: SvgTheme,
) -> Result<String, String> {
    if spec.cards.is_empty() {
        return Err("kpi_grid : 'cards' ne peut pas être vide".to_string());
    }
    let cols = spec.columns.clamp(1, 3);
    let rows = spec.cards.len().div_ceil(cols);
    let card_h = 166.0;
    let gap = 20.0;
    let total_h = (220.0 + rows as f64 * (card_h + gap)).max(420.0);

    let mut buf = String::with_capacity(4096);
    let y0 = write_editorial_header(
        &mut buf,
        total_h,
        title,
        subtitle,
        spec.kicker.as_deref(),
        theme,
    );

    let usable_w = W - 2.0 * MARGIN_X - gap * (cols as f64 - 1.0);
    let card_w = usable_w / cols as f64;

    for (idx, c) in spec.cards.iter().enumerate() {
        let r = idx / cols;
        let col = idx % cols;
        let x = MARGIN_X + col as f64 * (card_w + gap);
        let y = y0 + r as f64 * (card_h + gap);
        let pair = resolve_accent(c.accent.as_deref(), theme, idx);
        draw_card(
            &mut buf,
            &CardBox {
                x,
                y,
                w: card_w,
                h: card_h,
            },
            &CardContent {
                num: c.num.as_deref(),
                hero: c.value.as_deref(),
                title: &c.title,
                body: c.body.as_deref().unwrap_or(""),
                tag: c.tag.as_deref(),
            },
            &pair,
            theme,
        );
    }

    write_editorial_footer(&mut buf, total_h, spec.footer.as_deref(), theme);
    Ok(buf)
}

/// Mesures intrinsèques d'une carte de couche, calculées en interne sans
/// aucune coordonnée fournie par l'appelant.
struct CardMetrics {
    title_lines: Vec<String>,
    badge_on_own_line: bool,
    body_lines: Vec<String>,
    height: f64,
}

/// Cadre géométrique d'une carte, entièrement déduit du layout.
struct CardFrame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: &'static str,
}

/// Mesure une carte : wrap du titre, anti-collision titre/badge, wrap du corps
/// et hauteur intrinsèque (calcul bottom-up).
fn measure_card(item: &crate::LayerItem, card_w: f64) -> CardMetrics {
    let inner_w = (card_w - 2.0 * CARD_PAD).max(60.0);
    let title = item.title.trim();
    let badge = item
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // Anti-collision : si l'espace horizontal est insuffisant, le badge bascule
    // automatiquement sur une ligne dédiée sous le titre.
    let title_w = estimate_text_width(title, 17.0, true);
    let badge_w = badge
        .map(|b| (estimate_text_width(b, 11.5, true) + 16.0).min(inner_w))
        .unwrap_or(0.0);
    let badge_on_own_line = badge.is_some() && title_w + badge_w + 12.0 > inner_w;

    let title_avail = if badge_on_own_line {
        inner_w
    } else {
        (inner_w - badge_w - 12.0).max(80.0)
    };
    let title_lines = wrap_text(title, title_avail, 17.0, true);
    let body_lines = item
        .body
        .as_deref()
        .map(|d| wrap_text(d, inner_w, 13.5, false))
        .unwrap_or_default();

    // Hauteur bottom-up : chaque bloc consommé ajoute sa hauteur réelle.
    let mut height = CARD_PAD + title_lines.len() as f64 * 21.0;
    if badge_on_own_line {
        height += 6.0 + 22.0;
    }
    if !body_lines.is_empty() {
        height += 6.0 + body_lines.len() as f64 * 18.0;
    }
    height += CARD_PAD;

    CardMetrics {
        title_lines,
        badge_on_own_line,
        body_lines,
        height,
    }
}

/// Dessine une carte déjà mesurée : aucune géométrie n'est calculée ici.
fn draw_card_measured(
    buf: &mut String,
    frame: &CardFrame,
    item: &crate::LayerItem,
    accent: &AccentPair,
    pal: &crate::xml::Palette,
    m: &CardMetrics,
) {
    let CardFrame { x, y, w, h, fill } = *frame;
    let _ = writeln!(
        buf,
        r#"  <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="7" fill="{fill}" stroke="{}" stroke-width="1"/>"#,
        pal.grid
    );
    let _ = writeln!(
        buf,
        r#"  <rect x="{x:.1}" y="{y:.1}" width="4" height="{h:.1}" rx="2" fill="{}"/>"#,
        accent.fg
    );

    let mut cy = y + CARD_PAD + 15.0;

    // Titre sur une ou plusieurs lignes.
    for line in &m.title_lines {
        let _ = writeln!(
            buf,
            r#"  <text x="{:.1}" y="{cy:.1}" font-size="17" font-weight="700" fill="{}">{}</text>"#,
            x + CARD_PAD,
            pal.text,
            escape_xml(line)
        );
        cy += 21.0;
    }

    // Badge : à droite de la première ligne de titre, ou sur sa propre ligne.
    if let Some(b) = item
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let inner_w = (w - 2.0 * CARD_PAD).max(60.0);
        let bw = (estimate_text_width(b, 11.5, true) + 16.0).min(inner_w);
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
            bx + 8.0,
            by + 15.0,
            accent.fg,
            escape_xml(b)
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
                x + CARD_PAD,
                pal.muted,
                escape_xml(line)
            );
            cy += 18.0;
        }
    }
}

/// Diagramme en couches d'architecture empilées, totalement auto-adaptatif :
/// flex-wrap par bande, anti-collision titre/badge et hauteurs bottom-up.
/// L'appelant ne fournit que de la sémantique (aucune géométrie).
pub fn render_layers(
    spec: &LayersSpec,
    title: Option<&str>,
    subtitle: Option<&str>,
    theme: SvgTheme,
) -> Result<String, String> {
    if spec.layers.is_empty() {
        return Err("layers : 'layers' ne peut pas être vide".to_string());
    }

    // Capacité par rangée déduite de la largeur du canvas et de la largeur
    // minimale de carte : aucun paramètre géométrique n'est requis.
    let usable_w = W - 2.0 * MARGIN_X - 2.0 * BAND_PAD;
    let per_row = (((usable_w + CARD_GAP) / (MIN_CARD_W + CARD_GAP)).floor() as usize).max(1);
    let card_w = (usable_w - (per_row as f64 - 1.0) * CARD_GAP) / per_row as f64;

    struct RowLayout {
        items: Vec<(usize, CardMetrics)>,
        height: f64,
    }
    struct BandLayout {
        rows: Vec<RowLayout>,
        height: f64,
    }

    // Pré-mesure bottom-up : cartes -> rangées équilibrées -> bandes -> viewBox.
    let mut bands_layout: Vec<BandLayout> = Vec::with_capacity(spec.layers.len());
    for band in &spec.layers {
        let n = band.items.len();
        let mut rows: Vec<RowLayout> = Vec::new();
        if n > 0 {
            // Découpage en sous-lignes équilibrées (jamais plus de `per_row`).
            let row_count = n.div_ceil(per_row);
            let base = n / row_count;
            let extra = n % row_count;
            let mut start = 0;
            for r in 0..row_count {
                let take = base + usize::from(r < extra);
                let end = start + take;
                let mut row_h: f64 = 0.0;
                let mut items = Vec::with_capacity(take);
                for idx in start..end {
                    let m = measure_card(&band.items[idx], card_w);
                    row_h = row_h.max(m.height);
                    items.push((idx, m));
                }
                rows.push(RowLayout {
                    items,
                    height: row_h,
                });
                start = end;
            }
        }
        let mut band_h = BAND_HEADER_H + 8.0;
        for r in &rows {
            band_h += r.height + ROW_GAP;
        }
        bands_layout.push(BandLayout {
            rows,
            height: band_h,
        });
    }

    // Hauteur totale déduite de la pile réelle des bandes.
    let bands_total: f64 = bands_layout.iter().map(|b| b.height).sum::<f64>()
        + (bands_layout.len().saturating_sub(1) as f64) * BAND_GAP;
    let total_h = (bands_total + 250.0).max(440.0);

    let mut buf = String::with_capacity(8192);
    let y0 = write_editorial_header(
        &mut buf,
        total_h,
        title,
        subtitle,
        spec.kicker.as_deref(),
        theme,
    );

    let pal = palette(theme);
    let band_w = W - 2.0 * MARGIN_X;
    let editorial = matches!(theme, SvgTheme::Editorial);
    let band_bg = if editorial { "#F5F8FB" } else { pal.card };
    let card_fill = if editorial { "#FFFFFF" } else { pal.card };

    let mut y = y0;
    for (li, band) in spec.layers.iter().enumerate() {
        let layout = &bands_layout[li];
        let pair = resolve_accent(band.accent.as_deref(), theme, li);

        // Fond de bande : hauteur réelle déduite des rangées mesurées.
        let _ = writeln!(
            buf,
            r#"  <rect x="{MARGIN_X:.1}" y="{y:.1}" width="{band_w:.1}" height="{:.1}" rx="10" fill="{band_bg}" stroke="{}" stroke-width="1"/>"#,
            layout.height,
            pal.grid
        );
        let _ = writeln!(
            buf,
            r#"  <text x="{:.1}" y="{:.1}" font-size="13" font-weight="700" letter-spacing="1.2" fill="{}">{}</text>"#,
            MARGIN_X + BAND_PAD,
            y + 24.0,
            pair.fg,
            escape_xml(&band.name.to_uppercase())
        );
        if let Some(badge) = band.badge.as_deref().filter(|s| !s.trim().is_empty()) {
            draw_pill(&mut buf, MARGIN_X + band_w - 16.0, y + 8.0, badge, &pair);
        }

        // Rangées pré-mesurées : les cartes s'alignent sur la hauteur de rangée.
        let mut ry = y + BAND_HEADER_H;
        for row in &layout.rows {
            for (col, (idx, m)) in row.items.iter().enumerate() {
                let cx = MARGIN_X + BAND_PAD + col as f64 * (card_w + CARD_GAP);
                draw_card_measured(
                    &mut buf,
                    &CardFrame {
                        x: cx,
                        y: ry,
                        w: card_w,
                        h: row.height,
                        fill: card_fill,
                    },
                    &band.items[*idx],
                    &pair,
                    &pal,
                    m,
                );
            }
            ry += row.height + ROW_GAP;
        }

        // Flèche directionnelle entre bandes.
        if li + 1 < bands_layout.len() {
            let ax = W / 2.0;
            let ay1 = y + layout.height + 2.0;
            let ay2 = y + layout.height + BAND_GAP - 4.0;
            let _ = writeln!(
                buf,
                r#"  <line x1="{ax:.1}" y1="{ay1:.1}" x2="{ax:.1}" y2="{:.1}" stroke="{}" stroke-width="2"/>"#,
                ay2 - 7.0,
                pair.fg
            );
            let _ = writeln!(
                buf,
                r#"  <polygon points="{ax:.1},{ay2:.1} {:.1},{:.1} {:.1},{:.1}" fill="{}"/>"#,
                ax - 5.0,
                ay2 - 8.0,
                ax + 5.0,
                ay2 - 8.0,
                pair.fg
            );
        }
        y += layout.height + BAND_GAP;
    }

    write_editorial_footer(&mut buf, total_h, spec.footer.as_deref(), theme);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KpiCard, LayerBand, LayerItem, TimelineEvent};

    #[test]
    fn editorial_timeline_renders_valid_svg() {
        let spec = TimelineSpec {
            kicker: Some("COREM — TEST".into()),
            footer: Some("Source : Test".into()),
            events: vec![
                TimelineEvent {
                    date: "T1 2026".into(),
                    title: "Lancement".into(),
                    body: Some("Mise en place initiale du dispositif.".into()),
                    tag: Some("ACTIF".into()),
                    accent: Some("navy".into()),
                },
                TimelineEvent {
                    date: "T2 2026".into(),
                    title: "Bilan".into(),
                    body: Some("Premiers résultats consolidés.".into()),
                    tag: None,
                    accent: Some("teal".into()),
                },
            ],
        };
        let svg = render_timeline(&spec, Some("Frise"), Some("Chronologie"), SvgTheme::Editorial).unwrap();
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("T1 2026"));
        assert!(svg.contains("#0B3455"));
        assert!(svg.ends_with("</svg>\n"));
    }

    #[test]
    fn editorial_kpi_grid_and_layers_render_valid_svg() {
        let kpi = KpiGridSpec {
            kicker: None,
            footer: None,
            columns: 2,
            cards: vec![KpiCard {
                num: Some("01".into()),
                value: Some("42 M€".into()),
                title: "Budget".into(),
                body: Some("Montant affecté sur l'exercice.".into()),
                tag: Some("2026".into()),
                accent: Some("amber".into()),
            }],
        };
        let svg_k = render_kpi_grid(&kpi, Some("Chiffres"), None, SvgTheme::Editorial).unwrap();
        assert!(svg_k.contains("42 M€"));

        let layers = LayersSpec {
            kicker: None,
            footer: None,
            layers: vec![
                LayerBand {
                    name: "Collecte".into(),
                    badge: Some("L1".into()),
                    accent: Some("navy".into()),
                    items: vec![LayerItem {
                        title: "Flux".into(),
                        body: Some("Entrée".into()),
                        tag: None,
                    }],
                },
                LayerBand {
                    name: "Sortie".into(),
                    badge: None,
                    accent: Some("teal".into()),
                    items: vec![LayerItem {
                        title: "Livrable".into(),
                        body: None,
                        tag: Some("OK".into()),
                    }],
                },
            ],
        };
        let svg_l = render_layers(&layers, Some("Architecture"), None, SvgTheme::Editorial).unwrap();
        assert!(svg_l.contains("COLLECTE"));
        assert!(svg_l.contains("<polygon"));
    }
}
