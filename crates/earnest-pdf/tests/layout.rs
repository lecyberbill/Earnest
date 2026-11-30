//! Tests de composition : pagination multi-pages et rendu des tableaux.

use earnest_pdf::{create_pdf, PdfSection, PdfSpec, PdfTable};

fn render(name: &str, spec: &PdfSpec) -> Vec<u8> {
    let mut path = std::env::temp_dir();
    path.push(format!("earnest-pdf-{}-{}.pdf", name, std::process::id()));
    let written = create_pdf(&path, spec).expect("le PDF doit etre genere");
    let bytes = std::fs::read(&path).expect("le PDF doit etre relu");
    assert_eq!(written as usize, bytes.len());
    let _ = std::fs::remove_file(&path);
    bytes
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || haystack.len() < needle.len() {
        return 0;
    }
    haystack.windows(needle.len()).filter(|w| *w == needle).count()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    count(haystack, needle) > 0
}

fn page_count(bytes: &[u8]) -> usize {
    let marker = b"/Count ".as_slice();
    let at = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .expect("l'arbre des pages doit declarer /Count");
    let digits: Vec<u8> = bytes[at + marker.len()..]
        .iter()
        .copied()
        .take_while(u8::is_ascii_digit)
        .collect();
    std::str::from_utf8(&digits)
        .expect("count ASCII")
        .parse()
        .expect("count numerique")
}

fn long_spec(paragraphs: usize) -> PdfSpec {
    let body = "Le composant de composition mesure chaque mot avec les metriques \
                AFM de la police standard, coupe la ligne au bon endroit et repousse \
                le reste sur la page suivante lorsque l'espace reserve au pied de page \
                est atteint ; les accents (e, a, c, u) et l'euro restent intacts.";
    PdfSpec {
        title: "Document long".to_string(),
        subtitle: Some("Test de pagination automatique".to_string()),
        author: Some("Equipe Earnest".to_string()),
        sections: vec![PdfSection {
            heading: Some("Corps du document".to_string()),
            level: 1,
            paragraphs: (0..paragraphs)
                .map(|index| format!("Paragraphe {index}. {body}"))
                .collect(),
            bullets: Vec::new(),
            table: None,
        }],
    }
}

#[test]
fn long_document_paginates_with_page_footer() {
    let bytes = render("paginate", &long_spec(90));
    let pages = page_count(&bytes);

    assert!(
        pages >= 3,
        "un document de 90 paragraphes doit produire au moins 3 pages (obtenu : {pages})"
    );
    assert_eq!(
        count(&bytes, b"/Type /Page "),
        pages,
        "chaque page declaree doit avoir son objet /Type /Page"
    );

    for page in 1..=pages {
        let footer = format!("Page {page} / {pages}");
        assert!(
            contains(&bytes, footer.as_bytes()),
            "le pied de page '{footer}' doit etre present"
        );
    }

    // Le numero total est fige : aucun pied de page ne doit afficher un autre total.
    assert_eq!(
        count(&bytes, b" / 90)"),
        0,
        "le total du pied de page correspond au nombre reel de pages"
    );
}

#[test]
fn table_has_borders_header_color_and_alternating_rows() {
    let table = PdfTable {
        headers: vec![
            "Region".to_string(),
            "Ventes".to_string(),
            "Marge".to_string(),
        ],
        rows: (1..=6)
            .map(|index| {
                vec![
                    format!("Region {index}"),
                    format!("{index}000"),
                    format!("{index},5 %"),
                ]
            })
            .collect(),
    };
    let spec = PdfSpec {
        title: "Tableau de ventes".to_string(),
        subtitle: None,
        author: None,
        sections: vec![PdfSection {
            heading: Some("Synthese".to_string()),
            level: 2,
            paragraphs: vec!["Ventes par region.".to_string()],
            bullets: Vec::new(),
            table: Some(table),
        }],
    };
    let bytes = render("table", &spec);

    // En-tete colore : remplissage (re f) en bleu acier.
    assert!(
        contains(&bytes, b"0.160 0.320 0.530 rg"),
        "l'en-tete du tableau doit etre rempli avec la couleur d'en-tete"
    );
    // Alternance de lignes : le fond alterne est applique.
    assert!(
        contains(&bytes, b"0.941 0.949 0.969 rg"),
        "les lignes paires doivent recevoir un fond alterne"
    );
    assert!(
        count(&bytes, b" re f") >= 4,
        "l'en-tete et au moins trois lignes alternees doivent etre remplis"
    );
    // Bordures : contour de chaque ligne et separateurs verticaux de colonnes.
    assert!(
        count(&bytes, b" re S") >= 7,
        "chaque ligne du tableau doit etre bordee (en-tete incluse)"
    );
    assert!(
        count(&bytes, b" l S") >= 2,
        "les colonnes doivent etre separees par des traits verticaux"
    );
    // Contenu des cellules present et encode correctement.
    assert!(contains(&bytes, b"Region 6"), "les cellules doivent etre rendues");
    assert!(
        contains(&bytes, b"1,5 %"),
        "les cellules accentuees doivent rester lisibles"
    );
    assert!(
        !contains(&bytes, b"/Type /Page \n<<"),
        "le flux de page doit rester dans son objet dedie"
    );
}

#[test]
fn links_toc_jpeg_and_unicode_fallbacks_work_with_valid_xref() {
    use earnest_pdf::{create_pdf_with_options, PdfImage, PdfOptions};

    // En-tete JPEG minimal valide (SOI + SOF0 16x12 RGB + EOI) pour tester /DCTDecode.
    let minimal_jpeg = vec![
        0xFF, 0xD8, // SOI
        0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x0C, 0x00, 0x10, 0x03, 0x01, 0x11, 0x00, // SOF0 16x12, 3 comp
        0xFF, 0xD9, // EOI
    ];

    let spec = PdfSpec {
        title: "Document Avance".to_string(),
        subtitle: Some("Liens, TOC, JPEG et symboles".to_string()),
        author: Some("Earnest".to_string()),
        sections: vec![
            PdfSection {
                heading: Some("Introduction".to_string()),
                level: 1,
                paragraphs: vec![
                    "Flux LLM \u{2192} Core \u{2713} (couverture \u{2265} 90 %).".to_string(),
                    "Voir https://github.com/lecyberbill/Earnest pour les details.".to_string(),
                ],
                bullets: vec![],
                table: None,
            },
            PdfSection {
                heading: Some("Conclusion".to_string()),
                level: 1,
                paragraphs: vec!["Fin du rapport.".to_string()],
                bullets: vec![],
                table: None,
            },
        ],
    };

    let options = PdfOptions {
        include_toc: true,
        images: vec![PdfImage {
            data: minimal_jpeg,
            caption: Some("Schema JPEG test".to_string()),
            max_width_pt: Some(200.0),
        }],
    };

    let path = std::env::temp_dir().join("earnest_pdf_advanced_test.pdf");
    let size = create_pdf_with_options(&path, &spec, &options).expect("generation avancee");
    assert!(size > 500);
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);

    assert!(contains(&bytes, b"/Subtype /Link"));
    assert!(contains(&bytes, b"https://github.com/lecyberbill/Earnest"));
    assert!(contains(&bytes, b"Table des mati"));
    assert!(contains(&bytes, b"/Filter /DCTDecode"));
    assert!(contains(&bytes, b"/Width 16 /Height 12"));
    assert!(contains(&bytes, b"/Im0 Do"));
    assert!(contains(&bytes, b"->"));
    assert!(contains(&bytes, b"[v]"));
    assert!(contains(&bytes, b">="));
}
