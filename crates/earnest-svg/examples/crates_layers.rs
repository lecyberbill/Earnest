//! Génère le schéma en couches des 30 crates du workspace Earnest.
//!
//! L'appelant ne fournit **que** de la sémantique : noms, badges, descriptions.
//! Aucune coordonnée, largeur, hauteur ni nombre de colonnes n'est calculée ici :
//! tout le layout est déduit en interne par `earnest-svg`.

use earnest_svg::{
    create_svg, LayerBand, LayerItem, LayersSpec, SvgContent, SvgSpec, SvgTheme,
};

fn item(title: &str, tag: Option<&str>, body: Option<&str>) -> LayerItem {
    LayerItem {
        title: title.into(),
        body: body.map(Into::into),
        tag: tag.map(Into::into),
    }
}

fn band(name: &str, badge: &str, accent: &str, items: Vec<LayerItem>) -> LayerBand {
    LayerBand {
        name: name.into(),
        badge: Some(badge.into()),
        accent: Some(accent.into()),
        items,
    }
}

fn crates_layers() -> LayersSpec {
    LayersSpec {
        kicker: Some("Earnest · Architecture en couches".into()),
        footer: Some("Source : workspace Hernest — 30 crates".into()),
        layers: vec![
            band(
                "Fondations",
                "6",
                "navy",
                vec![
                    item("earnest-subagent-bus", Some("stable"), Some("Bus de messages inter-agents persistant.")),
                    item("kv-wal-engine", Some("stable"), Some("Journal WAL persistant et rejouable.")),
                    item("lockfree-ring", Some("stable"), Some("File circulaire sans verrou.")),
                    item("symbol-index", Some("stable"), Some("Index de symboles du workspace.")),
                    item("json-repair", Some("stable"), Some("Réparation tolérante de JSON tronqué.")),
                    item("expr-eval", Some("stable"), Some("Évaluateur d'expressions déterministe.")),
                ],
            ),
            band(
                "Primitives",
                "5",
                "teal",
                vec![
                    item("atomic-patch", Some("stable"), Some("Application atomique de patchs.")),
                    item("glob-ignore", Some("stable"), Some("Filtrage compatible gitignore.")),
                    item("shell-guard", Some("stable"), Some("Garde-fou d'exécution shell.")),
                    item("tool-guard", Some("stable"), Some("Validation des appels d'outils.")),
                    item("retry-budget", Some("stable"), Some("Budget borné de tentatives.")),
                ],
            ),
            band(
                "Moteurs",
                "4",
                "amber",
                vec![
                    item("context-trimmer", Some("stable"), Some("Compression déterministe du contexte.")),
                    item("token-compactor", Some("stable"), Some("Compactage des tokens répétés.")),
                    item("stream-cleaner", Some("stable"), Some("Nettoyage des flux LLM.")),
                    item("loop-detector", Some("stable"), Some("Détection des boucles d'agent.")),
                ],
            ),
            band(
                "Services",
                "4",
                "red",
                vec![
                    item("earnest-db", Some("stable"), Some("Base de données et migrations.")),
                    item("earnest-browser", Some("stable"), Some("Navigateur headless piloté.")),
                    item("web-reader", Some("stable"), Some("Extraction de contenu web.")),
                    item("earnest-pdf", Some("stable"), Some("Génération de documents PDF.")),
                ],
            ),
            band(
                "Applications",
                "11",
                "gold",
                vec![
                    item("app-chat", Some("beta"), Some("Conversation.")),
                    item("app-docs", Some("beta"), Some("Documentation.")),
                    item("app-rates", Some("beta"), Some("Taux et devises.")),
                    item("app-crm", Some("beta"), Some("Relation client.")),
                    item("app-erp", Some("beta"), Some("Gestion d'entreprise.")),
                    item("app-bi", Some("beta"), Some("Tableaux de bord.")),
                    item("app-mobile", Some("beta"), Some("Client mobile.")),
                    item("app-api", Some("beta"), Some("API publique.")),
                    item("app-web", Some("beta"), Some("Portail web.")),
                    item("app-admin", Some("beta"), Some("Console d'administration.")),
                    item("app-billing", Some("beta"), Some("Facturation.")),
                ],
            ),
        ],
    }
}

fn main() -> Result<(), String> {
    let spec = SvgSpec {
        title: Some("Earnest — 30 crates en couches".into()),
        subtitle: Some("Rendu auto-adaptatif : flex-wrap, anti-collision titre/badge, hauteurs bottom-up".into()),
        theme: SvgTheme::Editorial,
        content: SvgContent::Layers(crates_layers()),
    };
    let out = std::path::Path::new("../../docs/earnest_crates_layers.svg");
    let bytes = create_svg(out, &spec)?;
    println!("écrit {} ({} octets)", out.display(), bytes);
    Ok(())
}
