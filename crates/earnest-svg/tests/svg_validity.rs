use earnest_svg::{
    create_svg, render_svg, ChartSeries, ChartSpec, DiagramDirection, DiagramEdge, DiagramNode,
    DiagramSpec, SvgContent, SvgSpec, SvgTheme,
};

#[test]
fn bar_chart_renders_valid_svg_and_escapes_xml() {
    let spec = SvgSpec {
        title: Some("Ventes <T1> & T2".to_string()),
        subtitle: Some("Test \"quotes\"".to_string()),
        theme: SvgTheme::Dark,
        content: SvgContent::Bar(ChartSpec {
            labels: vec!["Jan".to_string(), "Fév".to_string(), "Mar".to_string()],
            series: vec![ChartSeries {
                name: "CA".to_string(),
                values: vec![120.0, 185.5, 90.0],
            }],
            unit: Some("k€".to_string()),
        }),
    };
    let svg = render_svg(&spec).expect("bar chart");
    assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.trim_end().ends_with("</svg>"));
    assert!(svg.contains("Ventes &lt;T1&gt; &amp; T2"));
    assert!(svg.contains("185.5 k€"));
}

#[test]
fn line_and_pie_charts_render_cleanly() {
    let line = render_svg(&SvgSpec {
        title: Some("Latence".to_string()),
        subtitle: None,
        theme: SvgTheme::Light,
        content: SvgContent::Line(ChartSpec {
            labels: vec!["10h".into(), "11h".into(), "12h".into()],
            series: vec![ChartSeries {
                name: "p95".into(),
                values: vec![42.0, 38.0, 51.0],
            }],
            unit: Some("ms".into()),
        }),
    })
    .expect("line chart");
    assert!(line.contains("<polyline"));
    assert!(line.contains("<circle"));

    let pie = render_svg(&SvgSpec {
        title: Some("Répartition".to_string()),
        subtitle: None,
        theme: SvgTheme::Dark,
        content: SvgContent::Pie(ChartSpec {
            labels: vec!["Rust".into(), "JS".into()],
            series: vec![ChartSeries {
                name: "Code".into(),
                values: vec![75.0, 25.0],
            }],
            unit: Some("%".into()),
        }),
    })
    .expect("pie chart");
    assert!(pie.contains("<path "));
    assert!(pie.contains("75.0%"));
}

#[test]
fn diagram_writes_file_with_nodes_and_arrows() {
    let dir = std::env::temp_dir().join("earnest_svg_test");
    let path = dir.join("arch.svg");
    let spec = SvgSpec {
        title: Some("Flux Earnest".to_string()),
        subtitle: None,
        theme: SvgTheme::Dark,
        content: SvgContent::Diagram(DiagramSpec {
            direction: DiagramDirection::LeftToRight,
            nodes: vec![
                DiagramNode {
                    id: "ui".into(),
                    label: "UI Desktop".into(),
                    sublabel: Some("Tauri".into()),
                    color: None,
                },
                DiagramNode {
                    id: "core".into(),
                    label: "earnest-core".into(),
                    sublabel: Some("Rust ReAct".into()),
                    color: Some("#34d399".into()),
                },
            ],
            edges: vec![DiagramEdge {
                from: "ui".into(),
                to: "core".into(),
                label: Some("HTTP/SSE".into()),
            }],
        }),
    };
    let bytes = create_svg(&path, &spec).expect("write svg");
    assert!(bytes > 200);
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("marker-end=\"url(#arrow)\""));
    assert!(content.contains("HTTP/SSE"));
    let _ = std::fs::remove_file(&path);
}
