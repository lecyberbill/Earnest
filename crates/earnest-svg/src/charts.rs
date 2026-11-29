//! Rendu des graphiques (barres, courbes, camembert) en SVG.

use crate::xml::{escape_xml, fmt_num, header_offset, palette, truncate_label, write_svg_header, Palette};
use crate::{ChartSpec, SvgTheme};
use std::f64::consts::PI;
use std::fmt::Write;

pub(crate) fn render_bar_chart(
    spec: &ChartSpec,
    title: Option<&str>,
    subtitle: Option<&str>,
    theme: SvgTheme,
) -> Result<String, String> {
    if spec.series.is_empty() || spec.labels.is_empty() {
        return Err("Le graphique en barres nécessite au moins un label et une série.".to_string());
    }
    let pal = palette(theme);
    let n_cats = spec.labels.len();
    let n_series = spec.series.len();
    let width: u32 = (680).max((n_cats as u32) * 76 + 140).min(1200);
    let height: u32 = 440;
    let top = header_offset(title, subtitle) + (if n_series > 1 { 26.0 } else { 8.0 });
    let left = 72.0;
    let right = 32.0;
    let bottom = 58.0;
    let plot_w = (width as f64) - left - right;
    let plot_h = (height as f64) - top - bottom;

    let max_val = spec
        .series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .filter(|v| v.is_finite())
        .fold(0.0_f64, f64::max);
    let scale_max = if max_val <= 0.0 { 1.0 } else { max_val * 1.12 };

    let mut out = String::with_capacity(4096);
    write_svg_header(&mut out, width, height, title, subtitle, &pal);

    if n_series > 1 {
        write_legend(&mut out, spec, &pal, top - 16.0);
    }

    // Grille horizontale (4 graduations)
    for i in 0..=4 {
        let frac = i as f64 / 4.0;
        let y = top + plot_h * (1.0 - frac);
        let val = scale_max * frac;
        let _ = writeln!(
            out,
            r#"  <line x1="{left:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-dasharray="3,4"/>"#,
            left + plot_w,
            pal.grid
        );
        let label = format_with_unit(val, spec.unit.as_deref());
        let _ = writeln!(
            out,
            r#"  <text x="{:.1}" y="{:.1}" text-anchor="end" font-size="11" fill="{}">{}</text>"#,
            left - 8.0,
            y + 4.0,
            pal.muted,
            escape_xml(&label)
        );
    }

    let group_w = plot_w / (n_cats as f64);
    let inner_pad = (group_w * 0.18).clamp(4.0, 20.0);
    let usable_group = (group_w - inner_pad * 2.0).max(8.0);
    let bar_gap = if n_series > 1 { 4.0 } else { 0.0 };
    let bar_w = ((usable_group - bar_gap * ((n_series - 1) as f64)) / (n_series as f64)).max(6.0);

    for (cat_idx, label) in spec.labels.iter().enumerate() {
        let gx = left + (cat_idx as f64) * group_w + inner_pad;
        for (s_idx, series) in spec.series.iter().enumerate() {
            let v = series.values.get(cat_idx).copied().unwrap_or(0.0).max(0.0);
            let bh = (v / scale_max) * plot_h;
            let bx = gx + (s_idx as f64) * (bar_w + bar_gap);
            let by = top + plot_h - bh;
            let color = pal.series[s_idx % pal.series.len()];
            let _ = writeln!(
                out,
                r#"  <rect x="{bx:.1}" y="{by:.1}" width="{bar_w:.1}" height="{bh:.1}" rx="4" fill="{color}"/>"#
            );
            let val_str = format_with_unit(v, spec.unit.as_deref());
            let _ = writeln!(
                out,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11" font-weight="600" fill="{}">{}</text>"#,
                bx + bar_w / 2.0,
                (by - 6.0).max(top + 10.0),
                pal.text,
                escape_xml(&val_str)
            );
        }
        let lx = left + (cat_idx as f64 + 0.5) * group_w;
        let ly = top + plot_h + 20.0;
        let _ = writeln!(
            out,
            r#"  <text x="{lx:.1}" y="{ly:.1}" text-anchor="middle" font-size="12" fill="{}">{}</text>"#,
            pal.text,
            escape_xml(&truncate_label(label, 14))
        );
    }

    out.push_str("</svg>\n");
    Ok(out)
}

pub(crate) fn render_line_chart(
    spec: &ChartSpec,
    title: Option<&str>,
    subtitle: Option<&str>,
    theme: SvgTheme,
) -> Result<String, String> {
    if spec.series.is_empty() || spec.labels.is_empty() {
        return Err("Le graphique en courbes nécessite au moins un label et une série.".to_string());
    }
    let pal = palette(theme);
    let n_pts = spec.labels.len();
    let n_series = spec.series.len();
    let width: u32 = (680).max((n_pts as u32) * 72 + 140).min(1200);
    let height: u32 = 440;
    let top = header_offset(title, subtitle) + (if n_series > 1 { 26.0 } else { 8.0 });
    let left = 72.0;
    let right = 36.0;
    let bottom = 58.0;
    let plot_w = (width as f64) - left - right;
    let plot_h = (height as f64) - top - bottom;

    let max_val = spec
        .series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .filter(|v| v.is_finite())
        .fold(0.0_f64, f64::max);
    let min_val = spec
        .series
        .iter()
        .flat_map(|s| s.values.iter().copied())
        .filter(|v| v.is_finite())
        .fold(0.0_f64, f64::min)
        .min(0.0);
    let span = (max_val - min_val).max(1.0) * 1.12;

    let mut out = String::with_capacity(4096);
    write_svg_header(&mut out, width, height, title, subtitle, &pal);

    if n_series > 1 {
        write_legend(&mut out, spec, &pal, top - 16.0);
    }

    for i in 0..=4 {
        let frac = i as f64 / 4.0;
        let y = top + plot_h * (1.0 - frac);
        let val = min_val + span * frac;
        let _ = writeln!(
            out,
            r#"  <line x1="{left:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-dasharray="3,4"/>"#,
            left + plot_w,
            pal.grid
        );
        let label = format_with_unit(val, spec.unit.as_deref());
        let _ = writeln!(
            out,
            r#"  <text x="{:.1}" y="{:.1}" text-anchor="end" font-size="11" fill="{}">{}</text>"#,
            left - 8.0,
            y + 4.0,
            pal.muted,
            escape_xml(&label)
        );
    }

    let step_x = if n_pts > 1 {
        plot_w / ((n_pts - 1) as f64)
    } else {
        0.0
    };

    for (s_idx, series) in spec.series.iter().enumerate() {
        let color = pal.series[s_idx % pal.series.len()];
        let mut points = String::new();
        let mut coords = Vec::with_capacity(n_pts);
        for i in 0..n_pts {
            let v = series.values.get(i).copied().unwrap_or(0.0);
            let x = if n_pts == 1 {
                left + plot_w / 2.0
            } else {
                left + (i as f64) * step_x
            };
            let y = top + plot_h * (1.0 - ((v - min_val) / span).clamp(0.0, 1.0));
            if !points.is_empty() {
                points.push(' ');
            }
            let _ = write!(points, "{x:.1},{y:.1}");
            coords.push((x, y, v));
        }
        if coords.len() >= 2 {
            let _ = writeln!(
                out,
                r#"  <polyline fill="none" stroke="{color}" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" points="{points}"/>"#
            );
        }
        for (x, y, v) in coords {
            let _ = writeln!(
                out,
                r#"  <circle cx="{x:.1}" cy="{y:.1}" r="4.5" fill="{color}" stroke="{}" stroke-width="2"/>"#,
                pal.bg
            );
            let val_str = format_with_unit(v, spec.unit.as_deref());
            let _ = writeln!(
                out,
                r#"  <text x="{x:.1}" y="{:.1}" text-anchor="middle" font-size="11" font-weight="600" fill="{}">{}</text>"#,
                (y - 10.0).max(top + 10.0),
                pal.text,
                escape_xml(&val_str)
            );
        }
    }

    for (i, label) in spec.labels.iter().enumerate() {
        let x = if n_pts == 1 {
            left + plot_w / 2.0
        } else {
            left + (i as f64) * step_x
        };
        let _ = writeln!(
            out,
            r#"  <text x="{x:.1}" y="{:.1}" text-anchor="middle" font-size="12" fill="{}">{}</text>"#,
            top + plot_h + 22.0,
            pal.text,
            escape_xml(&truncate_label(label, 14))
        );
    }

    out.push_str("</svg>\n");
    Ok(out)
}

pub(crate) fn render_pie_chart(
    spec: &ChartSpec,
    title: Option<&str>,
    subtitle: Option<&str>,
    theme: SvgTheme,
) -> Result<String, String> {
    let first = spec
        .series
        .first()
        .ok_or_else(|| "Le camembert nécessite au moins une série de valeurs.".to_string())?;
    if spec.labels.is_empty() || first.values.is_empty() {
        return Err("Le camembert nécessite des labels et des valeurs.".to_string());
    }
    let count = spec.labels.len().min(first.values.len());
    let total: f64 = first.values[..count]
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .sum();
    if total <= 0.0 {
        return Err("La somme des valeurs du camembert doit être positive.".to_string());
    }

    let pal = palette(theme);
    let width: u32 = 680;
    let top = header_offset(title, subtitle);
    let legend_h = (count as u32) * 28 + 40;
    let height: u32 = (top as u32 + 290).max(top as u32 + legend_h);
    let cx = 190.0;
    let cy = top + 135.0;
    let r = 112.0;

    let mut out = String::with_capacity(4096);
    write_svg_header(&mut out, width, height, title, subtitle, &pal);

    let mut angle = -PI / 2.0;
    for i in 0..count {
        let v = first.values[i].max(0.0);
        if v <= 0.0 {
            continue;
        }
        let frac = v / total;
        let sweep = frac * 2.0 * PI;
        let color = pal.series[i % pal.series.len()];

        if (frac - 1.0).abs() < 1e-6 {
            let _ = writeln!(
                out,
                r#"  <circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}" fill="{color}"/>"#
            );
        } else {
            let x1 = cx + r * angle.cos();
            let y1 = cy + r * angle.sin();
            let end = angle + sweep;
            let x2 = cx + r * end.cos();
            let y2 = cy + r * end.sin();
            let large = if sweep > PI { 1 } else { 0 };
            let _ = writeln!(
                out,
                r#"  <path d="M {cx:.1} {cy:.1} L {x1:.1} {y1:.1} A {r:.1} {r:.1} 0 {large} 1 {x2:.1} {y2:.1} Z" fill="{color}" stroke="{}" stroke-width="2"/>"#,
                pal.bg
            );
        }
        angle += sweep;
    }

    // Légende à droite
    let lx = 345.0;
    for i in 0..count {
        let v = first.values[i].max(0.0);
        let pct = (v / total) * 100.0;
        let ly = top + 28.0 + (i as f64) * 28.0;
        let color = pal.series[i % pal.series.len()];
        let _ = writeln!(
            out,
            r#"  <rect x="{lx:.1}" y="{:.1}" width="14" height="14" rx="3" fill="{color}"/>"#,
            ly - 11.0
        );
        let val_str = format_with_unit(v, spec.unit.as_deref());
        let text = format!(
            "{} — {} ({:.1}%)",
            truncate_label(&spec.labels[i], 20),
            val_str,
            pct
        );
        let _ = writeln!(
            out,
            r#"  <text x="{:.1}" y="{ly:.1}" font-size="13" fill="{}">{}</text>"#,
            lx + 22.0,
            pal.text,
            escape_xml(&text)
        );
    }

    out.push_str("</svg>\n");
    Ok(out)
}

fn write_legend(out: &mut String, spec: &ChartSpec, pal: &Palette, y: f64) {
    let mut x = 32.0;
    for (idx, s) in spec.series.iter().enumerate() {
        let color = pal.series[idx % pal.series.len()];
        let _ = writeln!(
            out,
            r#"  <rect x="{x:.1}" y="{:.1}" width="12" height="12" rx="3" fill="{color}"/>"#,
            y - 10.0
        );
        let label = truncate_label(&s.name, 16);
        let _ = writeln!(
            out,
            r#"  <text x="{:.1}" y="{y:.1}" font-size="12" fill="{}">{}</text>"#,
            x + 17.0,
            pal.text,
            escape_xml(&label)
        );
        x += 34.0 + (label.chars().count() as f64) * 7.2;
    }
}

fn format_with_unit(v: f64, unit: Option<&str>) -> String {
    let base = fmt_num(v);
    match unit {
        Some(u) if !u.trim().is_empty() => format!("{base} {u}"),
        _ => base,
    }
}
