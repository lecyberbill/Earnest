use earnest_office::{
    DocxSection, DocxSpec, DocxTable, PptxSlide, PptxSpec, PptxTable, XlsxSheet, XlsxSpec,
    create_docx, create_pptx, create_xlsx,
};
use serde_json::json;
use std::path::Path;

fn main() {
    let docs_dir = Path::new(r"D:\Projet\Hernest\docs");

    // 1. Word (.docx)
    let docx_path = docs_dir.join("earnest_overview.docx");
    let docx_spec = DocxSpec {
        title: "Earnest — Plateforme Agentique Souveraine".to_string(),
        subtitle: Some("Synthèse architecturale : Cockpit, IDE à gouvernance, BCPE, WFL & Crates".to_string()),
        author: Some("Earnest Office Generator".to_string()),
        sections: vec![
            DocxSection {
                heading: Some("1. Vision & Positionnement".to_string()),
                level: 1,
                paragraphs: vec![
                    "Earnest est un écosystème agentique local-first écrit en Rust natif (Tauri v2 + UI Vanilla ES6 zéro-build). Il combine un Cockpit d'exécution autonome (earnest-core) et un IDE à gouvernance cryptographique (earnest-ide).".to_string(),
                    "Objectif principal : permettre aux modèles locaux (Ollama, LM Studio) et cloud (DeepSeek, etc.) d'exécuter des tâches complexes de bout en bout tout en garantissant l'intégrité du code et la sécurité du poste.".to_string(),
                ],
                bullets: vec![],
                table: None,
                images: vec![],
            },
            DocxSection {
                heading: Some("2. Piliers de l'écosystème".to_string()),
                level: 1,
                paragraphs: vec![],
                bullets: vec![
                    "Earnest Desktop / Core (earnest-core + src-tauri) : moteur ReAct avec routage multi-modèles, Goal Mode, Mode Paranoïaque, Whisper.cpp à la demande, outils Office natifs et check_js_syntax.".to_string(),
                    "Earnest IDE (earnest-ide) : cycle Spec-First (Mode 3 Architecture -> Scellage SHA-256 -> Mode 2 Shadow Worktree -> Promotion atomique), éditeur Monaco et client LSP.".to_string(),
                    "Earnest BCPE (earnest-bcpe) : base de connaissances d'expérience (SQLite) capitalisant les incidents et solutions validées.".to_string(),
                    "Earnest WFL (earnest-wf-engine) : workflows YAML déterministes, studio visuel 3 panneaux et exécution planifiée.".to_string(),
                ],
                table: Some(DocxTable {
                    headers: vec!["Composant".to_string(), "Rôle".to_string(), "Techno".to_string()],
                    rows: vec![
                        vec!["earnest-core".to_string(), "Moteur ReAct, serveur HTTP, outils natifs & MCP".to_string(), "Rust / tiny_http / SQLite".to_string()],
                        vec!["earnest-desktop".to_string(), "Application bureau & cycle de vie sidecars".to_string(), "Tauri v2 / WebView2".to_string()],
                        vec!["earnest-ide".to_string(), "IDE à gouvernance Spec-First & Shadow Worktree".to_string(), "Rust / Monaco / LSP".to_string()],
                        vec!["earnest-office".to_string(), "Génération native .docx, .xlsx, .pptx sans Python".to_string(), "Rust / OpenXML / zip".to_string()],
                        vec!["js-syntax-check".to_string(), "Validation syntaxique .js & <script> HTML".to_string(), "Rust / node --check".to_string()],
                    ],
                }),
                images: vec![],
            },
            DocxSection {
                heading: Some("3. Modes de fonctionnement & Sécurité".to_string()),
                level: 1,
                paragraphs: vec![
                    "Les livrables générés sont dirigés par défaut vers Documents\\Earnest (ou un dossier cible personnalisable par run ou dans les paramètres).".to_string(),
                ],
                bullets: vec![
                    "Mode Libre : accès contrôlé aux outils système, Python, web et génération de livrables.".to_string(),
                    "Mode Paranoïaque : isolation type VM bloquant tout accès au disque et au terminal côté moteur.".to_string(),
                    "Mode Goal : exécution autonome longue durée avec Goal Gate de vérification finale obligatoire.".to_string(),
                ],
                table: None,
                images: vec![],
            },
        ],
        images: vec![],
    };
    let n1 = create_docx(&docx_path, &docx_spec).expect("docx");
    println!("DOCX OK: {} ({} bytes)", docx_path.display(), n1);

    // 2. Excel (.xlsx)
    let xlsx_path = docs_dir.join("earnest_architecture.xlsx");
    let xlsx_spec = XlsxSpec {
        sheets: vec![
            XlsxSheet {
                name: "Piliers".to_string(),
                headers: vec!["Module".to_string(), "Catégorie".to_string(), "Langage".to_string(), "Statut".to_string()],
                rows: vec![
                    vec![json!("earnest-core"), json!("Moteur ReAct & Serveur"), json!("Rust"), json!("Actif")],
                    vec![json!("src-tauri (earnest-desktop)"), json!("Desktop UI"), json!("Rust + JS ES6"), json!("Actif")],
                    vec![json!("earnest-ide"), json!("IDE Gouvernance"), json!("Rust + Monaco"), json!("Actif")],
                    vec![json!("earnest-bcpe"), json!("Base Expérience"), json!("Rust + SQLite"), json!("Actif")],
                    vec![json!("earnest-wf-engine"), json!("Workflows WFL"), json!("Rust + YAML"), json!("Actif")],
                ],
            },
            XlsxSheet {
                name: "Crates (25)".to_string(),
                headers: vec!["#".to_string(), "Crate".to_string(), "Domaine".to_string()],
                rows: vec![
                    vec![json!(1), json!("agent-scheduler"), json!("Orchestration DAG")],
                    vec![json!(2), json!("atomic-patch"), json!("Diff & Patch")],
                    vec![json!(3), json!("chromatix-vault"), json!("Chiffrement")],
                    vec![json!(4), json!("circuit-guard"), json!("Résilience")],
                    vec![json!(5), json!("context-trimmer"), json!("Contexte LLM")],
                    vec![json!(6), json!("cron-pulse"), json!("Planification")],
                    vec![json!(7), json!("dotenv-shield"), json!("Sécurité")],
                    vec![json!(8), json!("earnest-office"), json!("OpenXML (.docx/.xlsx/.pptx)")],
                    vec![json!(9), json!("expr-eval"), json!("Évaluation")],
                    vec![json!(10), json!("glob-ignore"), json!("Système de fichiers")],
                    vec![json!(11), json!("js-syntax-check"), json!("Validation JS/HTML")],
                    vec![json!(12), json!("json-repair"), json!("Réparation JSON")],
                    vec![json!(13), json!("kv-wal-engine"), json!("Stockage WAL/MVCC")],
                    vec![json!(14), json!("lockfree-ring"), json!("Concurrence")],
                    vec![json!(15), json!("log-sanitizer"), json!("Sécurité logs")],
                    vec![json!(16), json!("loop-detector"), json!("Anti-boucle ReAct")],
                    vec![json!(17), json!("react-resilience"), json!("Anti-stall & WFL")],
                    vec![json!(18), json!("retry-budget"), json!("Circuit breaker LLM")],
                    vec![json!(19), json!("shell-guard"), json!("Sécurité terminal")],
                    vec![json!(20), json!("stream-cleaner"), json!("Streaming <think>")],
                    vec![json!(21), json!("symbol-index"), json!("Indexation code")],
                    vec![json!(22), json!("token-compactor"), json!("Compaction contexte")],
                    vec![json!(23), json!("tool-guard"), json!("Garde-fou outils")],
                    vec![json!(24), json!("tool-output-cache"), json!("Cache LRU")],
                    vec![json!(25), json!("web-reader"), json!("Recherche & lecture web")],
                    vec![json!("Total"), json!("=COUNTA(B2:B26)"), json!("Crates dans crates/")],
                ],
            },
        ],
    };
    let n2 = create_xlsx(&xlsx_path, &xlsx_spec).expect("xlsx");
    println!("XLSX OK: {} ({} bytes)", xlsx_path.display(), n2);

    // 3. PowerPoint (.pptx)
    let pptx_path = docs_dir.join("earnest_presentation.pptx");
    let pptx_spec = PptxSpec {
        title: "Earnest — Présentation Projet".to_string(),
        theme: "dark".to_string(),
        slides: vec![
            PptxSlide {
                title: "Earnest : Agentic Operations & IDE".to_string(),
                subtitle: Some("Souveraineté locale, gouvernance par invariants & exécution ReAct".to_string()),
                bullets: vec![
                    "100 % Rust natif (Tauri v2 + UI Vanilla ES6 sans build)".to_string(),
                    "Compatible Ollama, LM Studio (dont Phi/Gemma/Qwen) et APIs Cloud".to_string(),
                    "25 crates spécialisés pour la résilience, la sécurité et la productivité".to_string(),
                ],
                table: None,
                notes: Some("Slide d'ouverture présentant la vision globale d'Earnest.".to_string()),
            },
            PptxSlide {
                title: "Cockpit Desktop & Outils Natifs".to_string(),
                subtitle: Some("De l'instruction vocale jusqu'au livrable Office vérifié".to_string()),
                bullets: vec![
                    "Dictée vocale locale via greffon Whisper.cpp à la demande".to_string(),
                    "Mode Goal : exécution longue durée avec Goal Gate de vérification".to_string(),
                    "Mode Paranoïaque : isolation totale sans accès disque ni terminal".to_string(),
                    "Génération native .docx, .xlsx, .pptx (earnest-office) et check_js_syntax".to_string(),
                ],
                table: None,
                notes: Some("Mettre en avant l'autonomie et les garde-fous du Cockpit.".to_string()),
            },
            PptxSlide {
                title: "Earnest IDE : Gouvernance Spec-First".to_string(),
                subtitle: Some("Éliminer la dérive des LLM sur les bases de code".to_string()),
                bullets: vec![],
                table: Some(PptxTable {
                    headers: vec!["Phase".to_string(), "Mécanisme".to_string(), "Garantie".to_string()],
                    rows: vec![
                        vec!["Mode 3 (Spec)".to_string(), "Définition des invariants & sondes".to_string(), "Contrat clair avant code".to_string()],
                        vec!["Scellage".to_string(), "Hash SHA-256 + lecture seule".to_string(), "Invariants infalsifiables".to_string()],
                        vec!["Mode 2 (Patch)".to_string(), "Git Shadow Worktree isolé".to_string(), "Zéro pollution du working tree".to_string()],
                        vec!["Promotion".to_string(), "Validation 100 % sondes & tests".to_string(), "Merge atomique sûr".to_string()],
                    ],
                }),
                notes: Some("Expliquer pourquoi les contrats scellés empêchent les contournements.".to_string()),
            },
        ],
    };
    let n3 = create_pptx(&pptx_path, &pptx_spec).expect("pptx");
    println!("PPTX OK: {} ({} bytes)", pptx_path.display(), n3);
}
