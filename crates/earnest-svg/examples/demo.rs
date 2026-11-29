#![forbid(unsafe_code)]

use earnest_svg::{
    create_svg, DiagramDirection, DiagramEdge, DiagramNode, DiagramSpec, SvgContent, SvgSpec,
    SvgTheme,
};
use std::path::PathBuf;

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("docs/earnest_architecture.svg"));

    let spec = SvgSpec {
        title: Some("Earnest — Pipeline de génération native".to_string()),
        subtitle: Some("Généré par earnest-svg (zéro dépendance)".to_string()),
        theme: SvgTheme::Dark,
        content: SvgContent::Diagram(DiagramSpec {
            direction: DiagramDirection::LeftToRight,
            nodes: vec![
                DiagramNode {
                    id: "llm".into(),
                    label: "Petit Modèle".into(),
                    sublabel: Some("JSON simple".into()),
                    color: Some("#38bdf8".into()),
                },
                DiagramNode {
                    id: "core".into(),
                    label: "earnest-core".into(),
                    sublabel: Some("create_svg / create_pdf".into()),
                    color: Some("#a78bfa".into()),
                },
                DiagramNode {
                    id: "svg".into(),
                    label: "earnest-svg".into(),
                    sublabel: Some("Graphiques & Diagrammes".into()),
                    color: Some("#34d399".into()),
                },
                DiagramNode {
                    id: "out".into(),
                    label: "Fichier .svg".into(),
                    sublabel: Some("XML valide & stylé".into()),
                    color: Some("#fbbf24".into()),
                },
            ],
            edges: vec![
                DiagramEdge {
                    from: "llm".into(),
                    to: "core".into(),
                    label: Some("tool call".into()),
                },
                DiagramEdge {
                    from: "core".into(),
                    to: "svg".into(),
                    label: Some("SvgSpec".into()),
                },
                DiagramEdge {
                    from: "svg".into(),
                    to: "out".into(),
                    label: Some("render".into()),
                },
            ],
        }),
    };

    let bytes = create_svg(&out_path, &spec).expect("Échec génération SVG");
    println!("SVG généré : {} ({} octets)", out_path.display(), bytes);
}
