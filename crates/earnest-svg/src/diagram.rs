//! Rendu de diagrammes d'architecture / flux (nœuds et flèches) en SVG.

use crate::xml::{escape_xml, header_offset, palette, truncate_label, write_svg_header};
use crate::{DiagramDirection, DiagramSpec, SvgTheme};
use std::collections::HashMap;
use std::fmt::Write;

pub(crate) fn render_diagram(
    spec: &DiagramSpec,
    title: Option<&str>,
    subtitle: Option<&str>,
    theme: SvgTheme,
) -> Result<String, String> {
    if spec.nodes.is_empty() {
        return Err("Le diagramme nécessite au moins un nœud.".to_string());
    }
    let pal = palette(theme);
    let node_w = 170.0;
    let node_h = 64.0;
    let gap_x = 88.0;
    let gap_y = 54.0;
    let cols = match spec.direction {
        DiagramDirection::LeftToRight => spec.nodes.len().clamp(1, 4),
        DiagramDirection::TopToBottom => 1.max((spec.nodes.len() as f64).sqrt().ceil() as usize).min(3),
    };
    let rows = spec.nodes.len().div_ceil(cols);

    let has_skip_arc = spec.edges.iter().any(|e| {
        let i1 = spec.nodes.iter().position(|n| n.id == e.from);
        let i2 = spec.nodes.iter().position(|n| n.id == e.to);
        match (i1, i2) {
            (Some(a), Some(b)) => a / cols == b / cols && a.abs_diff(b) > 1,
            _ => false,
        }
    });
    let top = header_offset(title, subtitle) + if has_skip_arc { 38.0 } else { 14.0 };

    let pad_x = 40.0;
    let width = ((pad_x * 2.0) + (cols as f64) * node_w + ((cols.saturating_sub(1)) as f64) * gap_x)
        .max(460.0) as u32;
    let height = (top + (rows as f64) * node_h + ((rows.saturating_sub(1)) as f64) * gap_y + 40.0)
        as u32;

    let mut positions: HashMap<&str, (f64, f64)> = HashMap::new();
    for (idx, node) in spec.nodes.iter().enumerate() {
        let (col, row) = match spec.direction {
            DiagramDirection::LeftToRight => (idx % cols, idx / cols),
            DiagramDirection::TopToBottom => (idx % cols, idx / cols),
        };
        let x = pad_x + (col as f64) * (node_w + gap_x);
        let y = top + (row as f64) * (node_h + gap_y);
        positions.insert(node.id.as_str(), (x, y));
    }

    let mut out = String::with_capacity(4096);
    write_svg_header(&mut out, width, height, title, subtitle, &pal);
    let _ = writeln!(
        out,
        r#"  <defs>
    <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M 0 1 L 10 5 L 0 9 z" fill="{}"/>
    </marker>
  </defs>"#,
        pal.muted
    );

    // Arêtes en premier (sous les boîtes), libellés collectés pour passer au-dessus
    let mut edge_labels: Vec<(f64, f64, String)> = Vec::new();
    for edge in &spec.edges {
        let (Some(&(x1, y1)), Some(&(x2, y2))) = (
            positions.get(edge.from.as_str()),
            positions.get(edge.to.as_str()),
        ) else {
            continue;
        };
        let same_row = (y1 - y2).abs() < 1.0;
        let skips_box = same_row && (x2 - x1).abs() > node_w + gap_x + 12.0;
        let (lx, ly) = if skips_box {
            let sx = x1 + node_w / 2.0;
            let sy = y1;
            let ex = x2 + node_w / 2.0;
            let ey = y2;
            let cx = (sx + ex) / 2.0;
            let cy = y1 - 54.0;
            let _ = writeln!(
                out,
                r#"  <path d="M {sx:.1} {sy:.1} Q {cx:.1} {cy:.1} {ex:.1} {ey:.1}" fill="none" stroke="{}" stroke-width="2" marker-end="url(#arrow)"/>"#,
                pal.muted
            );
            (cx, 0.25 * sy + 0.5 * cy + 0.25 * ey - 8.0)
        } else {
            let (sx, sy, ex, ey) = connect_boxes(x1, y1, x2, y2, node_w, node_h);
            if !same_row && (x1 - x2).abs() > 1.0 {
                let cx = (sx + ex) / 2.0;
                let cy = (sy + ey) / 2.0 - 18.0;
                let _ = writeln!(
                    out,
                    r#"  <path d="M {sx:.1} {sy:.1} Q {cx:.1} {cy:.1} {ex:.1} {ey:.1}" fill="none" stroke="{}" stroke-width="2" marker-end="url(#arrow)"/>"#,
                    pal.muted
                );
                (0.25 * sx + 0.5 * cx + 0.25 * ex, 0.25 * sy + 0.5 * cy + 0.25 * ey - 6.0)
            } else {
                let _ = writeln!(
                    out,
                    r#"  <line x1="{sx:.1}" y1="{sy:.1}" x2="{ex:.1}" y2="{ey:.1}" stroke="{}" stroke-width="2" marker-end="url(#arrow)"/>"#,
                    pal.muted
                );
                ((sx + ex) / 2.0, (sy + ey) / 2.0 - 8.0)
            }
        };
        if let Some(lbl) = &edge.label {
            edge_labels.push((lx, ly, truncate_label(lbl, 20)));
        }
    }

    // Nœuds
    for (idx, node) in spec.nodes.iter().enumerate() {
        let (x, y) = positions[node.id.as_str()];
        let accent = node
            .color
            .as_deref()
            .filter(|c| is_safe_color(c))
            .unwrap_or(pal.series[idx % pal.series.len()]);
        let _ = writeln!(
            out,
            r#"  <rect x="{x:.1}" y="{y:.1}" width="{node_w:.1}" height="{node_h:.1}" rx="10" fill="{}" stroke="{accent}" stroke-width="2"/>"#,
            pal.card
        );
        let _ = writeln!(
            out,
            r#"  <rect x="{x:.1}" y="{y:.1}" width="6" height="{node_h:.1}" rx="3" fill="{accent}"/>"#
        );
        let label_y = if node.sublabel.is_some() {
            y + 27.0
        } else {
            y + 37.0
        };
        let _ = writeln!(
            out,
            r#"  <text x="{:.1}" y="{label_y:.1}" text-anchor="middle" font-size="14" font-weight="600" fill="{}">{}</text>"#,
            x + node_w / 2.0 + 2.0,
            pal.text,
            escape_xml(&truncate_label(&node.label, 20))
        );
        if let Some(sub) = &node.sublabel {
            let _ = writeln!(
                out,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11" fill="{}">{}</text>"#,
                x + node_w / 2.0 + 2.0,
                y + 46.0,
                pal.muted,
                escape_xml(&truncate_label(sub, 24))
            );
        }
    }

    // Libellés d'arêtes rendus au-dessus avec fond pour rester toujours lisibles
    for (lx, ly, lbl) in edge_labels {
        let pill_w = (lbl.chars().count() as f64) * 6.2 + 12.0;
        let _ = writeln!(
            out,
            r#"  <rect x="{:.1}" y="{:.1}" width="{pill_w:.1}" height="16" rx="4" fill="{}"/>"#,
            lx - pill_w / 2.0,
            ly - 12.0,
            pal.bg
        );
        let _ = writeln!(
            out,
            r#"  <text x="{lx:.1}" y="{ly:.1}" text-anchor="middle" font-size="11" fill="{}">{}</text>"#,
            pal.muted,
            escape_xml(&lbl)
        );
    }

    out.push_str("</svg>\n");
    Ok(out)
}

fn connect_boxes(x1: f64, y1: f64, x2: f64, y2: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let cx1 = x1 + w / 2.0;
    let cy1 = y1 + h / 2.0;
    let cx2 = x2 + w / 2.0;
    let cy2 = y2 + h / 2.0;
    let dx = cx2 - cx1;
    let dy = cy2 - cy1;

    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            (x1 + w, cy1, x2, cy2)
        } else {
            (x1, cy1, x2 + w, cy2)
        }
    } else if dy >= 0.0 {
        (cx1, y1 + h, cx2, y2)
    } else {
        (cx1, y1, cx2, y2 + h)
    }
}

fn is_safe_color(c: &str) -> bool {
    let s = c.trim();
    s.starts_with('#') && (s.len() == 4 || s.len() == 7) && s[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}
