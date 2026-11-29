#![forbid(unsafe_code)]

use earnest_pdf::{create_pdf, PdfSection, PdfSpec, PdfTable};
use std::path::PathBuf;

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("docs/earnest_overview.pdf"));

    let spec = PdfSpec {
        title: "Earnest — Aperçu Architecture & Capacités".to_string(),
        subtitle: Some("Généré nativement par earnest-pdf (PDF 1.4, zéro dépendance)".to_string()),
        author: Some("Équipe Earnest".to_string()),
        sections: vec![
            PdfSection {
                heading: Some("1. Présentation générale".to_string()),
                level: 1,
                paragraphs: vec![
                    "Earnest est une plateforme d'agents autonomes conçue en Rust, capable d'orchestrer des outils locaux, des serveurs MCP et de générer des documents natifs (.docx, .xlsx, .pptx et désormais .pdf).".to_string(),
                    "Ce document teste l'encodage WinAnsiEncoding (é è ê à ç ù ô î û ë ï ü, €), l'échappement des caractères spéciaux (parenthèses (a), (b) et antislash \\), le word-wrap et la pagination A4.".to_string(),
                ],
                bullets: vec![
                    "Zéro dépendance externe dans earnest-pdf (invariant C8)".to_string(),
                    "Interdiction formelle du code unsafe : #![forbid(unsafe_code)] (invariant C9)".to_string(),
                    "Table xref exacte calculée en octets réels sur le buffer final".to_string(),
                    "Pieds de page automatiques « Page X / N » sur chaque page".to_string(),
                ],
                table: None,
            },
            PdfSection {
                heading: Some("2. Récapitulatif des modules".to_string()),
                level: 1,
                paragraphs: vec![
                    "Le crate earnest-pdf est structuré en quatre modules compacts et testés :".to_string(),
                ],
                bullets: vec![],
                table: Some(PdfTable {
                    headers: vec![
                        "Module".to_string(),
                        "Rôle principal".to_string(),
                        "Budget / Contrainte".to_string(),
                    ],
                    rows: vec![
                        vec![
                            "src/lib.rs".to_string(),
                            "API publique (PdfSpec, PdfSection, PdfTable, create_pdf)".to_string(),
                            "0 € / 0 dep".to_string(),
                        ],
                        vec![
                            "src/fonts.rs".to_string(),
                            "Encodage WinAnsiEncoding & métriques AFM Helvetica".to_string(),
                            "Accents + € (0x80)".to_string(),
                        ],
                        vec![
                            "src/layout.rs".to_string(),
                            "Composition A4 (595x842 pt), word-wrap, tableaux, pagination".to_string(),
                            "2 passes (Page X / N)".to_string(),
                        ],
                        vec![
                            "src/writer.rs".to_string(),
                            "Sérialisation PDF 1.4, offsets xref 10 chiffres, trailer".to_string(),
                            "Streams bruts".to_string(),
                        ],
                    ],
                }),
            },
        ],
    };

    let bytes = create_pdf(&out_path, &spec).expect("Échec génération PDF");
    println!("PDF généré : {} ({} octets)", out_path.display(), bytes);
}
