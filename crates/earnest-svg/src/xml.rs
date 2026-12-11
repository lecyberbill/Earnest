//! Échappement XML strict, palette de thèmes et utilitaires de rendu SVG.

use std::fmt::Write;

/// Thème visuel du SVG généré.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SvgTheme {
    #[default]
    Dark,
    Light,
    Editorial,
}

pub(crate) struct Palette {
    pub bg: &'static str,
    pub card: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    pub grid: &'static str,
    pub series: [&'static str; 6],
}

pub(crate) fn palette(theme: SvgTheme) -> Palette {
    match theme {
        SvgTheme::Dark => Palette {
            bg: "#0f172a",
            card: "#1e293b",
            text: "#f8fafc",
            muted: "#94a3b8",
            grid: "#334155",
            series: [
                "#38bdf8", "#34d399", "#a78bfa", "#fbbf24", "#f472b6", "#fb7185",
            ],
        },
        SvgTheme::Light => Palette {
            bg: "#ffffff",
            card: "#f8fafc",
            text: "#0f172a",
            muted: "#475569",
            grid: "#e2e8f0",
            series: [
                "#0284c7", "#059669", "#7c3aed", "#d97706", "#db2777", "#e11d48",
            ],
        },
        SvgTheme::Editorial => Palette {
            bg: "#FFFFFF",
            card: "#F5F8FB",
            text: "#0F1E2B",
            muted: "#6C7C8D",
            grid: "#D9E2EA",
            series: [
                "#0B3455", "#0E7C7B", "#A9631A", "#A32323", "#B8902A", "#39485A",
            ],
        },
    }
}

/// Échappe les caractères spéciaux XML et neutralise les caractères de contrôle.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {
                if c == '\n' || c == '\t' {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Formate un flottant proprement (sans `.0` inutile).
pub(crate) fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Tronque un libellé pour éviter les débordements visuels.
pub(crate) fn truncate_label(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars < 2 {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// Écrit l'en-tête SVG complet avec fond, titre et sous-titre optionnels.
pub(crate) fn write_svg_header(
    buf: &mut String,
    width: u32,
    height: u32,
    title: Option<&str>,
    subtitle: Option<&str>,
    pal: &Palette,
) {
    let _ = writeln!(
        buf,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" font-family="system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif">"#
    );
    if let Some(t) = title {
        let _ = writeln!(buf, "  <title>{}</title>", escape_xml(t));
    }
    let _ = writeln!(
        buf,
        r#"  <rect width="{width}" height="{height}" rx="12" fill="{}"/>"#,
        pal.bg
    );
    if let Some(t) = title {
        let _ = writeln!(
            buf,
            r#"  <text x="32" y="40" font-size="20" font-weight="700" fill="{}">{}</text>"#,
            pal.text,
            escape_xml(t)
        );
    }
    if let Some(sub) = subtitle {
        let y = if title.is_some() { 62 } else { 38 };
        let _ = writeln!(
            buf,
            r#"  <text x="32" y="{y}" font-size="13" fill="{}">{}</text>"#,
            pal.muted,
            escape_xml(sub)
        );
    }
}

pub(crate) fn header_offset(title: Option<&str>, subtitle: Option<&str>) -> f64 {
    match (title.is_some(), subtitle.is_some()) {
        (true, true) => 84.0,
        (true, false) => 64.0,
        (false, true) => 58.0,
        (false, false) => 28.0,
    }
}
