pub mod terminal;
pub mod artifacts;
pub mod fs;
pub mod skills;
pub mod web;
pub mod email;

use serde_json::Value;

pub fn resolve_kb_exe_path() -> std::path::PathBuf {
    let bin_name = if cfg!(windows) { "kb.exe" } else { "kb" };
    let mut candidates = Vec::new();
    if let Ok(env_bin) = std::env::var("EARNEST_KB_BIN") {
        let t = env_bin.trim();
        if !t.is_empty() {
            candidates.push(std::path::PathBuf::from(t));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(bin_name));
            candidates.push(dir.join("bin").join(bin_name));
            candidates.push(dir.join("../../../earnest-bcpe/target/release").join(bin_name));
            candidates.push(dir.join("../../../../earnest-bcpe/target/release").join(bin_name));
        }
    }
    #[cfg(windows)]
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        candidates.push(std::path::PathBuf::from(local_app).join("Earnest").join("bin").join(bin_name));
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        candidates.push(std::path::PathBuf::from(home).join(".local/share/earnest/bin").join(bin_name));
    }
    candidates.push(std::path::PathBuf::from("earnest-bcpe/target/release").join(bin_name));
    candidates.push(std::path::PathBuf::from("../earnest-bcpe/target/release").join(bin_name));
    candidates.push(std::path::PathBuf::from("../../earnest-bcpe/target/release").join(bin_name));
    candidates
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| std::path::PathBuf::from(bin_name))
}

pub fn resolve_kb_db_path() -> std::path::PathBuf {
    let mut candidates = Vec::new();
    if let Ok(env_db) = std::env::var("EARNEST_KB_DB") {
        let t = env_db.trim();
        if !t.is_empty() {
            candidates.push(std::path::PathBuf::from(t));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("kb.db"));
            candidates.push(dir.join("earnest-bcpe/kb.db"));
            candidates.push(dir.join("../../../earnest-bcpe/kb.db"));
            candidates.push(dir.join("../../../../earnest-bcpe/kb.db"));
        }
    }
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA") {
        candidates.push(std::path::PathBuf::from(appdata).join("Earnest/kb.db"));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let h = std::path::PathBuf::from(home);
        candidates.push(h.join(".earnest/kb.db"));
        candidates.push(h.join(".local/share/earnest-bcpe/kb.db"));
    }
    candidates.push(std::path::PathBuf::from("earnest-bcpe/kb.db"));
    candidates.push(std::path::PathBuf::from("../earnest-bcpe/kb.db"));
    candidates.push(std::path::PathBuf::from("../../earnest-bcpe/kb.db"));
    candidates.push(std::path::PathBuf::from("kb.db"));
    candidates
        .into_iter()
        .find(|p| p.exists())
        .unwrap_or_else(|| std::path::PathBuf::from("earnest-bcpe/kb.db"))
}

pub fn get_primitive_tools_schemas() -> Vec<Value> {
    vec![
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Recherche sur le web (DuckDuckGo) pour trouver des informations récentes, des cotations, des actualités ou des documentations en direct.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Mots-clés de recherche" },
                        "max_results": { "type": "integer", "description": "Nombre max de résultats (défaut: 5)" }
                    },
                    "required": ["query"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "web_fetch",
                "description": "Télécharge et extrait le texte d'une page web via son URL HTTP/HTTPS.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "L'URL complète de la page web à lire" },
                        "max_chars": { "type": "integer", "description": "Nombre max de caractères textuels à conserver (défaut: 6000)" }
                    },
                    "required": ["url"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_open",
                "description": "Ouvre une URL dans Chrome/Edge (CDP), attend le rendu JS et renvoie le texte lisible + la liste numérotée [ref_id] des éléments cliquables/champs.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "URL HTTP/HTTPS à ouvrir" },
                        "visible": { "type": "boolean", "description": "true pour afficher la fenêtre navigateur (défaut: false, headless)" }
                    },
                    "required": ["url"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_click",
                "description": "Clique sur un élément du navigateur par son numéro `ref_id` (ex: '2') ou sélecteur CSS, puis renvoie le nouveau snapshot.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Numéro ref_id (ex: '2') ou sélecteur CSS" }
                    },
                    "required": ["target"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_type",
                "description": "Saisit du texte dans un champ par son `ref_id` ou sélecteur CSS, avec soumission optionnelle.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string", "description": "Numéro ref_id (ex: '1') ou sélecteur CSS" },
                        "text": { "type": "string", "description": "Texte à saisir" },
                        "submit": { "type": "boolean", "description": "Soumettre/Entrée après saisie (défaut: false)" }
                    },
                    "required": ["target", "text"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_screenshot",
                "description": "Prend une capture d'écran PNG de la page courante dans le dossier de sortie.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Nom ou chemin du PNG (défaut: 'browser_capture.png')" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_close",
                "description": "Ferme la session navigateur CDP active.",
                "parameters": { "type": "object", "properties": {} }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "terminal_exec",
                "description": "Exécute une commande terminal sécurisée (PowerShell / Bash) pour inspecter l'hôte ou manipuler des fichiers.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "La commande exacte à exécuter" },
                        "timeout_sec": { "type": "integer", "description": "Délai limite en secondes (défaut: 30)" }
                    },
                    "required": ["command"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "store_memory",
                "description": "Persiste une information clé dans la mémoire à long terme (scope 'project' ou 'session').",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "description": "Clé d'identification de la mémoire" },
                        "content": { "type": "string", "description": "Contenu textuel ou Markdown à mémoriser" },
                        "scope": { "type": "string", "enum": ["project", "session"], "description": "Portée de rétention" }
                    },
                    "required": ["key", "content"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "recall_memory",
                "description": "Recherche et extrait une information précédemment mémorisée par sa clé.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "description": "Clé de la mémoire à retrouver" }
                    },
                    "required": ["key"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Lit le contenu numéroté d'un fichier texte sur disque (avec plage de lignes optionnelle start_line..end_line, max 400 lignes par appel).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier à lire" },
                        "start_line": { "type": "integer", "description": "Première ligne (1-based, optionnel)" },
                        "end_line": { "type": "integer", "description": "Dernière ligne (1-based inclus, optionnel)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Modifie précisément un fichier existant par patch atomique (remplace un bloc `target` unique par `replacement`).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier à modifier" },
                        "target": { "type": "string", "description": "Bloc de texte exact existant à remplacer" },
                        "replacement": { "type": "string", "description": "Nouveau texte de remplacement" }
                    },
                    "required": ["path", "target", "replacement"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "list_dir",
                "description": "Liste les fichiers et sous-dossiers d'un répertoire (hors .git, target, node_modules).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Répertoire à lister (défaut: '.')" },
                        "max_entries": { "type": "integer", "description": "Nombre max d'entrées (défaut: 80)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "grep_search",
                "description": "Recherche un motif texte dans les fichiers d'un répertoire ou fichier et retourne fichier, numéro de ligne et extrait.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Texte recherché" },
                        "path": { "type": "string", "description": "Répertoire ou fichier cible (défaut: '.')" },
                        "max_results": { "type": "integer", "description": "Nombre max de résultats (défaut: 30)" },
                        "case_sensitive": { "type": "boolean", "description": "Sensible à la casse (défaut: false)" }
                    },
                    "required": ["query"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "symbol_search",
                "description": "Indexe et recherche rapidement des symboles (fn, struct, enum, class, export, interface) dans le workspace avec lecture ciblée par plage de lignes (économise les tokens).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Nom ou motif flou du symbole recherché" },
                        "path": { "type": "string", "description": "Répertoire racine optionnel (défaut: '.')" },
                        "limit": { "type": "integer", "description": "Nombre max de résultats (défaut: 8)" },
                        "include_snippet": { "type": "boolean", "description": "Inclure un extrait ciblé autour de la ligne (défaut: true)" }
                    },
                    "required": ["query"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "workspace_map",
                "description": "Génère une carte compacte et priorisée du workspace (types avant fonctions, 1 ligne par fichier) optimisée pour les prompts LLM.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Répertoire racine optionnel (défaut: '.')" },
                        "max_files": { "type": "integer", "description": "Nombre max de fichiers listés (défaut: 25)" },
                        "max_symbols_per_file": { "type": "integer", "description": "Nombre max de symboles par fichier (défaut: 8)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_symbol",
                "description": "Lit uniquement le bloc de code d'un symbole (fonction, struct, classe) via symbol-index, au lieu de lire tout le fichier.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "symbol": { "type": "string", "description": "Nom du symbole à lire (ex: 'dispatch_tool', 'PdfSpec')" },
                        "path": { "type": "string", "description": "Fichier ou dossier racine optionnel (défaut: '.')" },
                        "before": { "type": "integer", "description": "Lignes de contexte avant le symbole (défaut: 2)" },
                        "after": { "type": "integer", "description": "Lignes de contexte après le symbole (défaut: 45)" }
                    },
                    "required": ["symbol"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "git_status",
                "description": "Affiche la branche courante et la liste compacte des fichiers modifiés/non suivis (git status --short).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Dépôt ou sous-dossier optionnel (défaut: '.')" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "git_diff",
                "description": "Affiche le diff Git compact (--stat + diff tronqué) des modifications en cours.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Fichier spécifique optionnel à inspecter" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "git_rollback",
                "description": "Restaure un seul fichier modifié à son dernier état commité (git checkout -- <path>).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin relatif exact du fichier à restaurer" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "restore_snapshot",
                "description": "Restaure un fichier à son état d'avant le dernier edit_file de ce run (fonctionne même sur les fichiers non suivis par Git).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier à restaurer" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "verify_tests",
                "description": "Exécute une commande de test ou de vérification (ex: 'cargo test', 'pytest', 'npm test') et renvoie un verdict structuré passed=true/false.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "Commande de test à exécuter" },
                        "workdir": { "type": "string", "description": "Répertoire de travail optionnel (défaut: '.')" }
                    },
                    "required": ["command"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "create_artifact",
                "description": "Génère un livrable matérialisé (Markdown, Python, Rust, HTML, etc.) sauvegardé sur disque.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "Titre du livrable" },
                        "content": { "type": "string", "description": "Contenu intégral du fichier" },
                        "artifact_type": { "type": "string", "description": "Type: markdown, rust, python, json, html" },
                        "file_path": { "type": "string", "description": "Chemin cible optionnel" }
                    },
                    "required": ["title", "content"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "create_svg",
                "description": "Génère un fichier SVG (.svg) propre sans écrire de XML : graphiques (bar, line, pie, donut, gauge, scatter) ou diagrammes (diagram). Idéal pour schémas et données.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Nom du fichier cible (.svg), ex: 'schema.svg'." },
                        "kind": { "type": "string", "description": "Type de visuel : 'bar', 'line', 'pie', 'donut', 'gauge', 'scatter' ou 'diagram'." },
                        "title": { "type": "string", "description": "Titre optionnel" },
                        "subtitle": { "type": "string", "description": "Sous-titre optionnel" },
                        "theme": { "type": "string", "description": "'dark' (défaut) ou 'light'" },
                        "labels": { "type": "array", "items": { "type": "string" }, "description": "Pour bar/line/pie/donut : noms des catégories" },
                        "values": { "type": "array", "items": { "type": "number" }, "description": "Pour bar/line/pie/donut : valeurs numériques" },
                        "value": { "type": "number", "description": "Pour gauge : valeur actuelle" },
                        "max": { "type": "number", "description": "Pour gauge : valeur maximale (défaut 100)" },
                        "label": { "type": "string", "description": "Pour gauge : libellé central optionnel" },
                        "points": { "type": "array", "items": { "type": "object" }, "description": "Pour scatter : [{ x, y, label }]" },
                        "series": { "type": "array", "items": { "type": "object" }, "description": "Optionnel (multi-séries bar/line) : [{ name, values: [...] }]" },
                        "unit": { "type": "string", "description": "Unité optionnelle (ex: '€', '%', 'ms')" },
                        "direction": { "type": "string", "description": "Pour diagram : 'lr' (gauche->droite, défaut) ou 'tb' (haut->bas)" },
                        "nodes": { "type": "array", "items": { "type": "object" }, "description": "Pour diagram : [{ id, label, sublabel }]" },
                        "edges": { "type": "array", "items": { "type": "object" }, "description": "Pour diagram : [{ from, to, label }]" }
                    },
                    "required": ["path", "kind"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "create_pdf",
                "description": "Génère un vrai document PDF (.pdf 1.4 A4) structuré sans Python ni dépendance externe. Passer un JSON structuré.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Nom du fichier ou chemin cible (.pdf). Si relatif, enregistré dans le dossier de sortie par défaut." },
                        "title": { "type": "string", "description": "Titre principal du document" },
                        "subtitle": { "type": "string", "description": "Sous-titre optionnel" },
                        "author": { "type": "string", "description": "Auteur optionnel" },
                        "include_toc": { "type": "boolean", "description": "Si true, ajoute une table des matières automatique en début de document" },
                        "sections": {
                            "type": "array",
                            "description": "Liste de sections : { heading, level (0|1|2|3), paragraphs: [...], bullets: [...], table: { headers: [...], rows: [[...]] } }",
                            "items": { "type": "object" }
                        }
                    },
                    "required": ["path", "title"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "create_docx",
                "description": "Génère un vrai document Word (.docx OpenXML) stylé sans Python. Passer un JSON structuré.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Nom du fichier ou chemin cible (.docx). Si relatif, enregistré dans le dossier de sortie par défaut." },
                        "title": { "type": "string", "description": "Titre principal du document" },
                        "subtitle": { "type": "string", "description": "Sous-titre optionnel" },
                        "author": { "type": "string", "description": "Auteur optionnel" },
                        "include_toc": { "type": "boolean", "description": "Si true, ajoute une table des matières automatique en début de document" },
                        "sections": {
                            "type": "array",
                            "description": "Liste de sections : { heading, level (1|2), paragraphs: [...], bullets: [...], table: { headers: [...], rows: [[...]] } }",
                            "items": { "type": "object" }
                        }
                    },
                    "required": ["path", "title"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "create_xlsx",
                "description": "Génère un vrai classeur Excel (.xlsx OpenXML) multi-onglets avec formules et largeurs auto, sans Python.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Nom du fichier ou chemin cible (.xlsx)." },
                        "sheets": {
                            "type": "array",
                            "description": "Onglets : [{ name, headers: [...], rows: [[val, ...]] }]. Les formules commencent par '=' (ex: '=SUM(B2:B5)').",
                            "items": { "type": "object" }
                        }
                    },
                    "required": ["path", "sheets"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "create_pptx",
                "description": "Génère une vraie présentation PowerPoint (.pptx OpenXML 16:9) avec thème dark/light, puces, tableaux et notes, sans Python.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Nom du fichier ou chemin cible (.pptx)." },
                        "title": { "type": "string", "description": "Titre de la présentation" },
                        "theme": { "type": "string", "description": "dark (défaut) ou light" },
                        "slides": {
                            "type": "array",
                            "description": "Slides : [{ title, subtitle, bullets: [...], table: { headers, rows }, notes }]",
                            "items": { "type": "object" }
                        }
                    },
                    "required": ["path", "title", "slides"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "send_email",
                "description": "Envoie un email via le client SMTP configuré dans Settings (avec pièces jointes optionnelles).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "to": { "type": "string", "description": "Adresse email destinataire (optionnel si destinataire par défaut configuré)" },
                        "subject": { "type": "string", "description": "Objet du mail" },
                        "body": { "type": "string", "description": "Contenu texte du mail" },
                        "attachments": {
                            "type": "array",
                            "description": "Chemins de fichiers à joindre (optionnel)",
                            "items": { "type": "string" }
                        }
                    },
                    "required": ["subject", "body"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "check_js_syntax",
                "description": "Vérifie la syntaxe JavaScript d'un fichier .js ou des blocs <script> inline d'un fichier .html via node --check. Retourne ok, scripts_checked, error et le numéro de ligne exact.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier .js ou .html à vérifier" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "list_skills",
                "description": "Liste les skills spécialisés disponibles pour l'agent (dont 'earnest-wfl' pour concevoir des workflows WFL).",
                "parameters": {
                    "type": "object",
                    "properties": {}
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_skill",
                "description": "Lit les instructions complètes d'un skill (ex: 'earnest-wfl' pour la syntaxe WFL, les actions, variables, pipes et boucles).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Nom du skill à lire (ex: 'earnest-wfl')" }
                    },
                    "required": ["name"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "kb_list_products",
                "description": "Liste tous les produits/technologies disponibles dans la base de connaissances d'expérience (BCPE) avant d'appeler kb_search.",
                "parameters": {
                    "type": "object",
                    "properties": {}
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "kb_search",
                "description": "Recherche dans la base de connaissances d'expérience (BCPE) les pièges, règles et solutions connus pour un produit (appelle kb_list_products si tu ne connais pas le product_id exact, ex: 'powershell', 'rust', 'earnest').",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "product_id": { "type": "string", "description": "Identifiant du produit ou technologie (ex: 'powershell', 'rust', 'earnest')" },
                        "query": { "type": "string", "description": "Mots-clés du problème rencontré, fonction ou symptôme" }
                    },
                    "required": ["product_id", "query"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "kb_propose",
                "description": "Enregistre une découverte, un bug résolu ou un piège évité dans la base de connaissances d'expérience (BCPE) pour qu'il ne se reproduise plus jamais.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "product_id": { "type": "string", "description": "Identifiant du produit (ex: 'powershell', 'rust', 'earnest')" },
                        "subject_key": { "type": "string", "description": "Clé slug unique du sujet (ex: 'powershell-pipe-syntax')" },
                        "kind": { "type": "string", "description": "Type d'entrée: 'piege', 'regle', 'catalogue'" },
                        "title": { "type": "string", "description": "Titre explicite du piège ou de la découverte" },
                        "symptom": { "type": "string", "description": "Message d'erreur exact ou symptôme constaté" },
                        "cause": { "type": "string", "description": "Cause racine technique identifiée" },
                        "correction": { "type": "string", "description": "Solution technique exacte appliquée pour corriger" },
                        "example": { "type": "string", "description": "Extrait de code minimal d'illustration (optionnel)" }
                    },
                    "required": ["product_id", "subject_key", "kind", "title", "correction"]
                }
            }
        })
    ]
}

