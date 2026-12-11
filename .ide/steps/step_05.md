## Étape 4 — Sonde géométrique `crates/earnest-svg/tests/layers_geometry.rs`

Nouveau fichier d'intégration. Reproduit la matrice 6/5/4/4/11 **sans aucun indice géométrique** :

```rust
//! Sonde géométrique : vérifie mathématiquement que le rendu `Layers` est
//! auto-adaptatif (aucun débordement, aucun chevauchement) sur une matrice
//! dense de 30 crates réparties en bandes de 6, 5, 4, 4 et 11 items.

use earnest_svg::{create_svg, LayerBand, LayerItem, LayersSpec, SvgContent, SvgSpec, SvgTheme};

fn item(title: &str, badge: Option<&str>, description: Option<&str>) -> LayerItem {
    LayerItem {
        title: title.into(),
        badge: badge.map(Into::into),
        description: description.map(Into::into),
    }
}

fn dense_spec() -> LayersSpec {
    LayersSpec {
        title: Some("30 crates".into()),
        subtitle: Some("Matrice dense".into()),
        kicker: None,
        bands: vec![
            LayerBand {
                name: "Fondations".into(),
                badge: Some("6".into()),
                accent: Some("navy".into()),
                items: vec![
                    item("earnest-subagent-bus", Some("stable"), Some("Bus de messages inter-agents.")),
                    item("kv-wal-engine", Some("stable"), Some("Journal WAL persistant.")),
                    item("lockfree-ring", Some("stable"), Some("File circulaire sans verrou.")),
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
                    item("context-trimmer", Some("stable"), Some("Compression de contexte.")),
                    item("token-compactor", Some("stable"), Some("Compactage de tokens.")),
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
                    item("earnest-browser", Some("stable"), Some("Navigateur headless.")),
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

#[test]
fn dense_layers_matrix_has_no_overflow_no_overlap() {
    let spec = SvgSpec {
        title: Some("30 crates".into()),
        subtitle: Some("Matrice dense".into()),
        theme: SvgTheme::Editorial,
        content: SvgContent::Layers(dense_spec()),
    };
    let svg = create_svg(&spec).expect("rendu OK");

    let mut cards: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut bands: Vec<(f64, f64, f64, f64)> = Vec::new();
    for line in svg.lines() {
        if line.contains(r#"rx="7""#) {
            if let (Some(x), Some(y), Some(w), Some(h)) =
                (attr(line, "x"), attr(line, "y"), attr(line, "width"), attr(line, "height"))
            {
                cards.push((x, y, w, h));
            }
        } else if line.contains(r#"rx="10""#) {
            if let (Some(x), Some(y), Some(w), Some(h)) =
                (attr(line, "x"), attr(line, "y"), attr(line, "width"), attr(line, "height"))
            {
                bands.push((x, y, w, h));
            }
        }
    }
    assert_eq!(cards.len(), 30, "30 cartes attendues, trouvé {}", cards.len());
    assert_eq!(bands.len(), 5, "5 bandes attendues, trouvé {}", bands.len());

    for i in 0..cards.len() {
        for j in (i + 1)..cards.len() {
            let (ax, ay, aw, ah) = cards[i];
            let (bx, by, bw, bh) = cards[j];
            let overlap = ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah;
            assert!(!overlap, "cartes {i} et {j} se chevauchent: {:?} vs {:?}", cards[i], cards[j]);
        }
    }

    for (ci, &(cx, cy, cw, ch)) in cards.iter().enumerate() {
        let inside = bands.iter().any(|&(bx, by, bw, bh)| {
            cx >= bx - 0.5 && cy >= by - 0.5 && cx + cw <= bx + bw + 0.5 && cy + ch <= by + bh + 0.5
        });
        assert!(inside, "carte {ci} ({cx},{cy},{cw},{ch}) hors de toute bande");
    }

    let mut title_boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut badge_boxes: Vec<(f64, f64, f64, f64)> = Vec::new();
    for line in svg.lines() {
        if line.contains("<text") && line.contains("font-size=\"17\"") {
            let x = attr(line, "x").unwrap_or(0.0);
            let y = attr(line, "y").unwrap_or(0.0);
            let content = line.split('>').nth(1).and_then(|s| s.split('<').next()).unwrap_or("");
            let w = content.chars().count() as f64 * 17.0 * 0.60 + 2.0;
            title_boxes.push((x, y - 17.0, w, 21.0));
        } else if line.contains(r#"rx="11""#) {
            if let (Some(x), Some(y), Some(w)) = (attr(line, "x"), attr(line, "y"), attr(line, "width")) {
                badge_boxes.push((x, y, w, 22.0));
            }
        }
    }
    for (ti, &(tx, ty, tw, th)) in title_boxes.iter().enumerate() {
        let in_card = cards.iter().any(|&(cx, cy, cw, ch)| {
            tx >= cx - 0.5 && tx + tw <= cx + cw + 0.5 && ty >= cy - 0.5 && ty + th <= cy + ch + 0.5
        });
        assert!(in_card, "titre {ti} déborde de sa carte: ({tx},{ty},{tw},{th})");
        for (bi, &(bx, by, bw, bh)) in badge_boxes.iter().enumerate() {
            let overlap = tx < bx + bw && bx < tx + tw && ty < by + bh && by < ty + th;
            assert!(!overlap, "badge {bi} chevauche titre {ti}: {:?} vs {:?}", (bx, by, bw, bh), (tx, ty, tw, th));
        }
    }
}
```

