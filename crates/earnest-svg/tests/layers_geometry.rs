//! Sonde géométrique : vérifie mathématiquement que le rendu `Layers` est
//! réellement auto-adaptatif (aucun débordement, aucun chevauchement) sur une
//! matrice dense de 30 cartes réparties en bandes de 6, 5, 4, 4 et 11 items.
//!
//! L'appelant ne fournit **que** de la sémantique (titres, badges, textes) :
//! aucun nombre de colonnes, aucune largeur, aucune hauteur.

use earnest_svg::{
    render_svg, LayerBand, LayerItem, LayersSpec, SvgContent, SvgSpec, SvgTheme,
};

fn item(title: &str, tag: Option<&str>, body: Option<&str>) -> LayerItem {
    LayerItem {
        title: title.into(),
        body: body.map(Into::into),
        tag: tag.map(Into::into),
    }
}

fn dense_spec() -> LayersSpec {
    LayersSpec {
        kicker: None,
        footer: None,
        layers: vec![
            LayerBand {
                name: "Fondations".into(),
                badge: Some("6".into()),
                accent: Some("navy".into()),
                items: vec![
                    item(
                        "earnest-subagent-bus",
                        Some("stable"),
                        Some("Bus de messages inter-agents."),
                    ),
                    item("kv-wal-engine", Some("stable"), Some("Journal WAL persistant.")),
                    item(
                        "lockfree-ring",
                        Some("stable"),
                        Some("File circulaire sans verrou."),
                    ),
                    item("symbol-index", Some("stable"), Some("Index de symboles rapide.")),
                    item("json-repair", Some("stable"), Some("Réparation JSON tolérante.")),
                    item("expr-eval", Some("stable"), Some("Évaluateur d'expressions.")),
                ],
            },
            LayerBand {
                name: "Primitives".into(),
                badge: Some("5".into()),
                accent: Some("teal".into()),
                items: vec![
                    item("atomic-patch", Some("stable"), Some("Patchs atomiques.")),
                    item("glob-ignore", Some("stable"), Some("Filtrage gitignore.")),
                    item("shell-guard", Some("stable"), Some("Garde-fou shell.")),
                    item("tool-guard", Some("stable"), Some("Garde-fou outils.")),
                    item("retry-budget", Some("stable"), Some("Budget de tentatives.")),
                ],
            },
            LayerBand {
                name: "Moteurs".into(),
                badge: Some("4".into()),
                accent: Some("amber".into()),
                items: vec![
                    item(
                        "context-trimmer",
                        Some("stable"),
                        Some("Compression de contexte."),
                    ),
                    item(
                        "token-compactor",
                        Some("stable"),
                        Some("Compactage de tokens."),
                    ),
                    item("stream-cleaner", Some("stable"), Some("Nettoyage de flux.")),
                    item("loop-detector", Some("stable"), Some("Détection de boucles.")),
                ],
            },
            LayerBand {
                name: "Services".into(),
                badge: Some("4".into()),
                accent: Some("red".into()),
                items: vec![
                    item("earnest-db", Some("stable"), Some("Base de données.")),
                    item(
                        "earnest-browser",
                        Some("stable"),
                        Some("Navigateur headless."),
                    ),
                    item("web-reader", Some("stable"), Some("Lecteur web.")),
                    item("earnest-pdf", Some("stable"), Some("Génération PDF.")),
                ],
            },
            LayerBand {
                name: "Applications".into(),
                badge: Some("11".into()),
                accent: Some("gold".into()),
                items: vec![
                    item("app-chat", Some("beta"), Some("Conversation.")),
                    item("app-docs", Some("beta"), Some("Documentation.")),
                    item("app-rates", Some("beta"), Some("Taux et devises.")),
                    item("app-crm", Some("beta"), Some("Relation client.")),
                    item("app-erp", Some("beta"), Some("Gestion entreprise.")),
                    item("app-bi", Some("beta"), Some("Tableaux de bord.")),
                    item("app-mobile", Some("beta"), Some("Client mobile.")),
                    item("app-api", Some("beta"), Some("API publique.")),
                    item("app-web", Some("beta"), Some("Portail web.")),
                    item("app-admin", Some("beta"), Some("Console admin.")),
                    item("app-billing", Some("beta"), Some("Facturation.")),
                ],
            },
        ],
    }
}

fn attr(line: &str, name: &str) -> Option<f64> {
    let pat = format!("{name}=\"");
    line.split(&pat).nth(1)?.split('"').next()?.parse().ok()
}

/// Largeur estimée d'un texte, volontairement conservatrice (même ratio que le
/// moteur interne) : si la marge tient ici, elle tient dans le rendu réel.
fn text_width(content: &str, font_size: f64, bold: bool) -> f64 {
    let ratio = if bold { 0.60 } else { 0.54 };
    content.chars().count() as f64 * font_size * ratio + 2.0
}

fn text_content(line: &str) -> &str {
    line.split('>')
        .nth(1)
        .and_then(|s| s.split('<').next())
        .unwrap_or("")
}

fn contains(outer: (f64, f64, f64, f64), inner: (f64, f64, f64, f64)) -> bool {
    let (ox, oy, ow, oh) = outer;
    let (ix, iy, iw, ih) = inner;
    ix >= ox - 0.5 && iy >= oy - 0.5 && ix + iw <= ox + ow + 0.5 && iy + ih <= oy + oh + 0.5
}

fn overlaps(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

#[test]
fn dense_layers_matrix_has_no_overflow_no_overlap() {
    let spec = SvgSpec {
        title: Some("30 cartes".into()),
        subtitle: Some("Matrice dense".into()),
        theme: SvgTheme::Editorial,
        content: SvgContent::Layers(dense_spec()),
    };
    let svg = render_svg(&spec).expect("rendu OK");

    // Cartes (rx=7), bandes (rx=10), badges/pilules (rx=11), filets d'accent (rx=2).
    let mut cards: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut bands: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut pills: Vec<(f64, f64, f64, f64)> = Vec::new();
    // (boîte, est_un_titre)
    let mut texts: Vec<((f64, f64, f64, f64), bool)> = Vec::new();

    for line in svg.lines() {
        if line.contains(r#"rx="7""#) {
            if let (Some(x), Some(y), Some(w), Some(h)) = (
                attr(line, "x"),
                attr(line, "y"),
                attr(line, "width"),
                attr(line, "height"),
            ) {
                cards.push((x, y, w, h));
            }
        } else if line.contains(r#"rx="10""#) {
            if let (Some(x), Some(y), Some(w), Some(h)) = (
                attr(line, "x"),
                attr(line, "y"),
                attr(line, "width"),
                attr(line, "height"),
            ) {
                bands.push((x, y, w, h));
            }
        } else if line.contains(r#"rx="11""#) {
            if let (Some(x), Some(y), Some(w)) =
                (attr(line, "x"), attr(line, "y"), attr(line, "width"))
            {
                pills.push((x, y, w, 22.0));
            }
        } else if line.contains("<text") {
            let font = attr(line, "font-size").unwrap_or(0.0);
            if (font - 17.0).abs() < 0.01 || (font - 13.5).abs() < 0.01 {
                let x = attr(line, "x").unwrap_or(0.0);
                let y = attr(line, "y").unwrap_or(0.0);
                let w = text_width(text_content(line), font, (font - 17.0).abs() < 0.01);
                // `y` est une ligne de base : la boîte monte d'environ une fonte.
                texts.push(((x, y - font, w, font * 1.25), (font - 17.0).abs() < 0.01));
            }
        }
    }

    assert_eq!(cards.len(), 30, "30 cartes attendues, trouvé {}", cards.len());
    assert_eq!(bands.len(), 5, "5 bandes attendues, trouvé {}", bands.len());
    assert!(!pills.is_empty(), "des badges/pilules sont attendus");
    assert!(!texts.is_empty(), "des textes de carte sont attendus");

    // (c) Aucune carte ne chevauche une autre carte.
    for i in 0..cards.len() {
        for j in (i + 1)..cards.len() {
            assert!(
                !overlaps(cards[i], cards[j]),
                "cartes {i} et {j} se chevauchent : {:?} vs {:?}",
                cards[i],
                cards[j]
            );
        }
    }

    // (c) Aucune carte ne sort de sa bande.
    for (ci, &card) in cards.iter().enumerate() {
        let inside = bands.iter().any(|&band| contains(band, card));
        assert!(inside, "carte {ci} {card:?} hors de toute bande");
    }

    // Le viewBox englobe bien toute la pile de bandes.
    let vb_h = svg
        .lines()
        .next()
        .and_then(|l| {
            let pat = "viewBox=\"0 0 ";
            l.split(pat).nth(1)?.split('"').next()
        })
        .and_then(|s| s.split_whitespace().nth(1))
        .and_then(|h| h.parse::<f64>().ok())
        .expect("viewBox présent");
    for (bi, &(_, by, _, bh)) in bands.iter().enumerate() {
        assert!(
            by + bh <= vb_h + 0.5,
            "bande {bi} dépasse le viewBox : bas={} > {vb_h}",
            by + bh
        );
    }

    // (a) Aucun texte ne dépasse les bords de sa carte.
    for (ti, &(box_, is_title)) in texts.iter().enumerate() {
        let kind = if is_title { "titre" } else { "texte" };
        let inside = cards.iter().any(|&card| contains(card, box_));
        assert!(
            inside,
            "{kind} {ti} déborde de sa carte : boîte {box_:?} content={:?}",
            svg.lines()
                .find(|l| l.contains("<text") && attr(l, "x") == Some(box_.0))
                .map(text_content)
                .unwrap_or("")
        );
    }

    // (b) Aucun badge ne chevauche un titre.
    for (pi, &pill) in pills.iter().enumerate() {
        for (ti, &(title_box, is_title)) in texts.iter().enumerate() {
            if !is_title {
                continue;
            }
            assert!(
                !overlaps(pill, title_box),
                "badge {pi} {pill:?} chevauche titre {ti} {title_box:?}"
            );
        }
    }
}

/// Les bandes denses (6 et 11 items) doivent produire plusieurs rangées : la
/// hauteur d'une bande doit croître avec le nombre d'items, sans géométrie
/// fournie par l'appelant.
#[test]
fn dense_bands_wrap_into_multiple_rows() {
    let spec = SvgSpec {
        title: None,
        subtitle: None,
        theme: SvgTheme::Editorial,
        content: SvgContent::Layers(dense_spec()),
    };
    let svg = render_svg(&spec).expect("rendu OK");

    let bands: Vec<(f64, f64)> = svg
        .lines()
        .filter(|l| l.contains(r#"rx="10""#))
        .filter_map(|l| Some((attr(l, "y")?, attr(l, "height")?)))
        .collect();
    assert_eq!(bands.len(), 5);

    // Le moteur déduit la capacité par rangée de la largeur du canvas : avec la
    // largeur minimale de carte calibrée, 3 cartes tiennent par rangée. Les
    // bandes se répartissent donc en rangées équilibrées :
    //   6 items -> 3+3 (2 rangées)   5 items -> 3+2 (2 rangées)
    //   4 items -> 2+2 (2 rangées)  11 items -> 3+3+3+2 (4 rangées)
    // Une bande plus dense (11 items) doit donc être strictement plus haute,
    // et une bande de 4 items ne peut pas dépasser une bande de 6 items.
    let h4a = bands[2].1;
    let h4b = bands[3].1;
    assert!((h4a - h4b).abs() < 0.5, "bandes de 4 items de hauteur égale");
    assert!(
        bands[0].1 >= h4a - 0.5,
        "la bande de 6 items ne peut pas être plus courte qu'une bande de 4"
    );
    assert!(
        bands[1].1 >= h4a - 0.5,
        "la bande de 5 items ne peut pas être plus courte qu'une bande de 4"
    );
    assert!(
        bands[4].1 > bands[0].1,
        "la bande de 11 items ({}) doit être plus haute que celle de 6 ({})",
        bands[4].1,
        bands[0].1
    );
    // La bande de 11 items occupe 4 rangées contre 2 pour celle de 6 :
    // sa hauteur doit donc approcher le double de la partie « rangées ».
    assert!(
        bands[4].1 > bands[0].1 * 1.4,
        "4 rangées contre 2 : hauteur {} vs {}",
        bands[4].1,
        bands[0].1
    );

    // Aucune bande ne se chevauche verticalement, et l'ordre est croissant.
    for w in bands.windows(2) {
        assert!(w[0].0 + w[0].1 <= w[1].0 + 0.5, "bandes qui se chevauchent : {w:?}");
    }
}
