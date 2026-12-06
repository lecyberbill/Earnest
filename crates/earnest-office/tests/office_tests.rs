use earnest_office::{
    DocxSection, DocxSpec, DocxTable, PptxSlide, PptxSpec, PptxTable, XlsxSheet, XlsxSpec,
    create_docx, create_pptx, create_xlsx,
};
use serde_json::json;
use std::fs::File;
use std::io::Read;
use zip::ZipArchive;

fn read_zip_entry(path: &std::path::Path, entry_name: &str) -> String {
    let f = File::open(path).unwrap();
    let mut zip = ZipArchive::new(f).unwrap();
    let mut file = zip.by_name(entry_name).unwrap();
    let mut s = String::new();
    file.read_to_string(&mut s).unwrap();
    s
}

#[test]
fn generates_valid_docx_with_escaping_and_table() {
    let path = std::env::temp_dir().join("earnest_office_test.docx");
    let spec = DocxSpec {
        title: "Rapport <Test> & Co".to_string(),
        subtitle: Some("Synthèse Q4".to_string()),
        author: Some("Earnest".to_string()),
        sections: vec![DocxSection {
            heading: Some("Résultats".to_string()),
            level: 1,
            paragraphs: vec!["Ligne avec \"guillemets\" & caractères spéciaux.".to_string()],
            bullets: vec!["Point 1".to_string(), "Point 2".to_string()],
            table: Some(DocxTable {
                headers: vec!["Modèle".to_string(), "Score".to_string()],
                rows: vec![vec!["Qwen".to_string(), "9.5".to_string()]],
            }),
            images: vec![],
        }],
        images: vec![],
    };
    let size = create_docx(&path, &spec).unwrap();
    assert!(size > 500);
    let doc_xml = read_zip_entry(&path, "word/document.xml");
    assert!(doc_xml.contains("Rapport &lt;Test&gt; &amp; Co"));
    assert!(doc_xml.contains("<w:tbl>"));
    assert!(doc_xml.contains("Qwen"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn generates_valid_xlsx_with_formulas_and_multisheet() {
    let path = std::env::temp_dir().join("earnest_office_test.xlsx");
    let spec = XlsxSpec {
        sheets: vec![
            XlsxSheet {
                name: "Ventes/2026*?".to_string(),
                headers: vec!["Produit".to_string(), "Montant".to_string()],
                rows: vec![
                    vec![json!("A"), json!(100)],
                    vec![json!("B"), json!(250.5)],
                    vec![json!("Total"), json!("=SUM(B2:B3)")],
                ],
            },
            XlsxSheet {
                name: "Ventes/2026*?".to_string(),
                headers: vec!["Note".to_string()],
                rows: vec![vec![json!("OK & vérifié")]],
            },
        ],
    };
    let size = create_xlsx(&path, &spec).unwrap();
    assert!(size > 500);
    let wb_xml = read_zip_entry(&path, "xl/workbook.xml");
    assert!(wb_xml.contains("Ventes2026"));
    let s1 = read_zip_entry(&path, "xl/worksheets/sheet1.xml");
    assert!(s1.contains("<f>SUM(B2:B3)</f>"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn generates_valid_pptx_with_slides_table_and_notes() {
    let path = std::env::temp_dir().join("earnest_office_test.pptx");
    let spec = PptxSpec {
        title: "Deck Earnest".to_string(),
        theme: "dark".to_string(),
        slides: vec![
            PptxSlide {
                title: "Introduction".to_string(),
                subtitle: Some("Présentation".to_string()),
                bullets: vec!["Point A & B".to_string()],
                table: None,
                notes: Some("Note orateur".to_string()),
            },
            PptxSlide {
                title: "Comparatif".to_string(),
                subtitle: None,
                bullets: vec![],
                table: Some(PptxTable {
                    headers: vec!["Critère".to_string(), "Valeur".to_string()],
                    rows: vec![vec!["Vitesse".to_string(), "Rapide".to_string()]],
                }),
                notes: None,
            },
        ],
    };
    let size = create_pptx(&path, &spec).unwrap();
    assert!(size > 500);
    let pres = read_zip_entry(&path, "ppt/presentation.xml");
    assert!(pres.contains("slide1") || pres.contains("rIdS1"));
    let s2 = read_zip_entry(&path, "ppt/slides/slide2.xml");
    assert!(s2.contains("<a:tbl>"));
    let _ = std::fs::remove_file(&path);
}
