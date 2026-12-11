#![forbid(unsafe_code)]
//! `earnest-svg` — génération de graphiques et diagrammes SVG propres, zéro dépendance externe.

mod charts;
mod diagram;
mod infographic;
mod layout;
pub mod xml;

pub use xml::{escape_xml, SvgTheme};

/// Série numérique pour un graphique en barres ou en courbes.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeries {
    pub name: String,
    pub values: Vec<f64>,
}

/// Spécification d'un graphique (`bar`, `line` ou `pie`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartSpec {
    pub labels: Vec<String>,
    pub series: Vec<ChartSeries>,
    pub unit: Option<String>,
}

/// Direction de mise en page d'un diagramme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiagramDirection {
    #[default]
    LeftToRight,
    TopToBottom,
}

/// Nœud d'un diagramme d'architecture ou de flux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramNode {
    pub id: String,
    pub label: String,
    pub sublabel: Option<String>,
    pub color: Option<String>,
}

/// Flèche reliant deux nœuds d'un diagramme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

/// Spécification d'un diagramme boîtes/flèches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiagramSpec {
    pub direction: DiagramDirection,
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
}

/// Point d'un nuage de points (`scatter`).
#[derive(Debug, Clone, PartialEq)]
pub struct ScatterPoint {
    pub x: f64,
    pub y: f64,
    pub label: Option<String>,
}

/// Spécification d'un graphique en nuage de points (`scatter`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScatterSpec {
    pub points: Vec<ScatterPoint>,
    pub x_label: Option<String>,
    pub y_label: Option<String>,
}

/// Spécification d'une jauge (`gauge`).
#[derive(Debug, Clone, PartialEq)]
pub struct GaugeSpec {
    pub value: f64,
    pub max: f64,
    pub label: Option<String>,
    pub unit: Option<String>,
}

/// Événement d'une frise chronologique éditoriale (`timeline`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEvent {
    pub date: String,
    pub title: String,
    pub body: Option<String>,
    pub tag: Option<String>,
    pub accent: Option<String>,
}

/// Spécification d'une frise chronologique (`timeline`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimelineSpec {
    pub kicker: Option<String>,
    pub footer: Option<String>,
    pub events: Vec<TimelineEvent>,
}

/// Carte d'une grille KPI / chiffres clés (`kpi_grid`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KpiCard {
    pub num: Option<String>,
    pub value: Option<String>,
    pub title: String,
    pub body: Option<String>,
    pub tag: Option<String>,
    pub accent: Option<String>,
}

/// Spécification d'une grille KPI (`kpi_grid`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KpiGridSpec {
    pub kicker: Option<String>,
    pub footer: Option<String>,
    pub columns: usize,
    pub cards: Vec<KpiCard>,
}

/// Élément d'une couche d'architecture (`layers`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerItem {
    pub title: String,
    pub body: Option<String>,
    pub tag: Option<String>,
}

/// Bandeau de couche d'architecture (`layers`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerBand {
    pub name: String,
    pub badge: Option<String>,
    pub accent: Option<String>,
    pub items: Vec<LayerItem>,
}

/// Spécification d'un diagramme en couches (`layers`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayersSpec {
    pub kicker: Option<String>,
    pub footer: Option<String>,
    pub layers: Vec<LayerBand>,
}

/// Contenu structuré d'un SVG.
#[derive(Debug, Clone, PartialEq)]
pub enum SvgContent {
    Bar(ChartSpec),
    Line(ChartSpec),
    Pie(ChartSpec),
    Donut(ChartSpec),
    Gauge(GaugeSpec),
    Scatter(ScatterSpec),
    Diagram(DiagramSpec),
    Timeline(TimelineSpec),
    KpiGrid(KpiGridSpec),
    Layers(LayersSpec),
}

/// Description complète du SVG à générer.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgSpec {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub theme: SvgTheme,
    pub content: SvgContent,
}

/// Rend le document SVG en mémoire.
pub fn render_svg(spec: &SvgSpec) -> Result<String, String> {
    let title = spec.title.as_deref();
    let subtitle = spec.subtitle.as_deref();
    match &spec.content {
        SvgContent::Bar(c) => charts::render_bar_chart(c, title, subtitle, spec.theme),
        SvgContent::Line(c) => charts::render_line_chart(c, title, subtitle, spec.theme),
        SvgContent::Pie(c) => charts::render_radial_chart(c, title, subtitle, spec.theme, false),
        SvgContent::Donut(c) => charts::render_radial_chart(c, title, subtitle, spec.theme, true),
        SvgContent::Gauge(g) => charts::render_gauge_chart(g, title, subtitle, spec.theme),
        SvgContent::Scatter(s) => charts::render_scatter_chart(s, title, subtitle, spec.theme),
        SvgContent::Diagram(d) => diagram::render_diagram(d, title, subtitle, spec.theme),
        SvgContent::Timeline(tl) => infographic::render_timeline(tl, title, subtitle, spec.theme),
        SvgContent::KpiGrid(kg) => infographic::render_kpi_grid(kg, title, subtitle, spec.theme),
        SvgContent::Layers(ly) => infographic::render_layers(ly, title, subtitle, spec.theme),
    }
}

/// Génère et écrit un fichier `.svg` sur disque. Retourne le nombre d'octets écrits.
pub fn create_svg(path: &std::path::Path, spec: &SvgSpec) -> Result<u64, String> {
    let svg = render_svg(spec)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    std::fs::write(path, svg.as_bytes())
        .map_err(|err| format!("écriture impossible de {} : {err}", path.display()))?;
    Ok(svg.len() as u64)
}
