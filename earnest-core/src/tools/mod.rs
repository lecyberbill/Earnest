pub mod terminal;
pub mod artifacts;
pub mod fs;
pub mod docs_read;
pub mod skills;
pub mod web;
pub mod email;
pub mod tasks;
pub mod transcribe;
pub mod archive;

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
                "description": "Méta-recherche web parallèle sans API key (DuckDuckGo, Bing RSS, HackerNews Algolia, GitHub Repos, crates.io, Wikipedia) avec fusion RRF et déduplication.",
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
                "name": "fact_check",
                "description": "Recherche web 1-shot style GhostQuery : méta-recherche parallèle + deep-fetch Markdown des top URLs + synthèse RAG factuelle par le LLM local/actif. Idéal pour économiser des tours et des tokens.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Question ou mots-clés à vérifier" },
                        "max_results": { "type": "integer", "description": "Nombre max de sources (défaut: 3)" },
                        "deep_fetch": { "type": "boolean", "description": "Télécharger et extraire le contenu Markdown complet des top URLs (défaut: true)" },
                        "synthesize": { "type": "boolean", "description": "Synthétiser une réponse factuelle via le LLM local (défaut: true)" }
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
                "description": "Modifie un fichier existant par patch atomique. Deux modes : soit un bloc `target` unique + `replacement`, soit un tableau `edits: [{target, replacement}, ...]` appliqué en tout-ou-rien.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier à modifier" },
                        "target": { "type": "string", "description": "Bloc de texte exact existant à remplacer" },
                        "replacement": { "type": "string", "description": "Nouveau texte de remplacement (mode simple)" },
                        "edits": {
                            "type": "array",
                            "description": "Liste d'éditions atomiques tout-ou-rien [{target, replacement}]",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "target": { "type": "string" },
                                    "replacement": { "type": "string" }
                                },
                                "required": ["target", "replacement"]
                            }
                        }
                    },
                    "required": ["path"]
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
                "description": "Génère un fichier SVG (.svg) propre sans écrire de XML : graphiques (bar, line, pie, donut, gauge, scatter), diagrammes (diagram) ou infographies éditoriales (timeline, kpi_grid, layers).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Nom du fichier cible (.svg), ex: 'schema.svg'." },
                        "kind": { "type": "string", "description": "Type de visuel : 'bar', 'line', 'pie', 'donut', 'gauge', 'scatter', 'diagram', 'timeline', 'kpi_grid' ou 'layers'." },
                        "title": { "type": "string", "description": "Titre optionnel" },
                        "subtitle": { "type": "string", "description": "Sous-titre optionnel" },
                        "kicker": { "type": "string", "description": "Surtitre éditorial optionnel (pour timeline/kpi_grid/layers)" },
                        "footer": { "type": "string", "description": "Source / pied de page optionnel (pour timeline/kpi_grid/layers)" },
                        "theme": { "type": "string", "description": "'dark' (défaut), 'light' ou 'editorial'" },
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
                        "edges": { "type": "array", "items": { "type": "object" }, "description": "Pour diagram : [{ from, to, label }]" },
                        "events": { "type": "array", "items": { "type": "object" }, "description": "Pour timeline : [{ date, title, body, tag, accent }]" },
                        "columns": { "type": "integer", "description": "Pour kpi_grid : nombre de colonnes (1-3, défaut 2)" },
                        "cards": { "type": "array", "items": { "type": "object" }, "description": "Pour kpi_grid : [{ num, value, title, body, tag, accent }]" },
                        "layers": { "type": "array", "items": { "type": "object" }, "description": "Pour layers : [{ name, badge, accent, items: [{ title, body, tag }] }]" }
                    },
                    "required": ["path", "kind"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "transcribe_media",
                "description": "Transcrit un fichier audio/vidéo (.mp4, .mp3, .wav, .m4a...) ou une URL vidéo/podcast en texte/Markdown horodaté ou sous-titres SRT via Whisper local (zéro coût LLM).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "source": { "type": "string", "description": "Chemin absolu du fichier média ou URL (si yt-dlp installé)" },
                        "language": { "type": "string", "description": "Code langue ('fr', 'en', 'auto' par défaut)" },
                        "format": { "type": "string", "description": "Format de sortie : 'md' (défaut, horodaté), 'txt' ou 'srt'" },
                        "output_path": { "type": "string", "description": "Nom ou chemin du fichier de sortie (défaut: transcription.md)" }
                    },
                    "required": ["source"]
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
                        "images": {
                            "type": "array",
                            "description": "Images PNG/JPEG/SVG à embarquer (compatibles avec les .svg générés par create_svg) : [{ path, caption, max_width_pt }]",
                            "items": { "type": "object" }
                        },
                        "sections": {
                            "type": "array",
                            "description": "Liste de sections : { heading, level (0|1|2|3), paragraphs: [...], bullets: [...], table: { headers: [...], rows: [[...]] }, images: [{ path, caption }] }",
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
                        "images": {
                            "type": "array",
                            "description": "Images PNG/JPEG/SVG à embarquer en fin de document (compatibles avec create_svg) : [{ path, caption, max_width_inches }]",
                            "items": { "type": "object" }
                        },
                        "sections": {
                            "type": "array",
                            "description": "Liste de sections : { heading, level (1|2), paragraphs: [...], bullets: [...], table: { headers: [...], rows: [[...]] }, images: [{ path, caption, max_width_inches }] }",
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
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "kb_get",
                "description": "Lit une entrée complète de la base de connaissances (BCPE) par entry_id ou par product_id + subject_key avant d'appliquer sa correction.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "entry_id": { "type": "integer", "description": "Identifiant numérique de l'entrée (optionnel si product_id + subject_key fournis)" },
                        "product_id": { "type": "string", "description": "Identifiant du produit (optionnel)" },
                        "subject_key": { "type": "string", "description": "Clé slug du sujet (optionnel)" },
                        "include_deps": { "type": "boolean", "description": "Inclure les dépendances liées (optionnel)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "kb_report_incident",
                "description": "Signale un écart entre attendu et observé dans BCPE et récupère les entrées proches sans créer d'entrée.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "product_id": { "type": "string", "description": "Identifiant du produit" },
                        "expected": { "type": "string", "description": "Comportement attendu" },
                        "observed": { "type": "string", "description": "Comportement réellement observé" },
                        "log_excerpt": { "type": "string", "description": "Extrait de log ou erreur (optionnel)" },
                        "script_ref": { "type": "string", "description": "Référence du script/commande (optionnel)" }
                    },
                    "required": ["product_id", "expected", "observed"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "kb_record_outcome",
                "description": "Enregistre le résultat réel d'utilisation d'une entrée BCPE ('ok' ou 'ko' avec note explicative).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "entry_id": { "type": "integer", "description": "Identifiant de l'entrée BCPE" },
                        "outcome": { "type": "string", "enum": ["ok", "ko"], "description": "Résultat constaté: 'ok' ou 'ko'" },
                        "note": { "type": "string", "description": "Note explicative (requise si outcome='ko')" }
                    },
                    "required": ["entry_id", "outcome"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "kb_confirm",
                "description": "Confirme une entrée BCPE par une exécution réelle réussie (exit_code=0 + commande + extrait de sortie).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "entry_id": { "type": "integer", "description": "Identifiant de l'entrée BCPE" },
                        "command": { "type": "string", "description": "Commande réellement exécutée" },
                        "exit_code": { "type": "integer", "description": "Code de sortie observé (doit être 0)" },
                        "output_excerpt": { "type": "string", "description": "Extrait de la sortie réelle" },
                        "note": { "type": "string", "description": "Note optionnelle" }
                    },
                    "required": ["entry_id", "command", "exit_code", "output_excerpt"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "find_files",
                "description": "Recherche des fichiers par motif glob (ex: '**/*.rs', 'src/*.ts') dans un répertoire en ignorant .git/target/node_modules.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Dossier racine (défaut: '.')" },
                        "pattern": { "type": "string", "description": "Motif glob (ex: '**/*.rs', '*.md')" },
                        "max_results": { "type": "integer", "description": "Nombre max de fichiers retournés (défaut: 100)" }
                    },
                    "required": ["pattern"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "delete_file",
                "description": "Supprime un fichier unique du disque (refuse les dossiers et chemins système sensibles).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin exact du fichier à supprimer" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "move_file",
                "description": "Déplace ou renomme un fichier/dossier (crée les dossiers parents de destination si besoin).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "from": { "type": "string", "description": "Chemin source" },
                        "to": { "type": "string", "description": "Chemin destination" }
                    },
                    "required": ["from", "to"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_pdf",
                "description": "Extrait le texte lisible d'un fichier PDF local (y compris flux FlateDecode).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier .pdf" },
                        "max_chars": { "type": "integer", "description": "Nombre max de caractères retournés (défaut: 12000)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_docx",
                "description": "Extrait le texte structuré (paragraphes et tableaux) d'un document Word .docx.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier .docx" },
                        "max_chars": { "type": "integer", "description": "Nombre max de caractères retournés (défaut: 12000)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_xlsx",
                "description": "Extrait les feuilles et cellules d'un classeur Excel .xlsx.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier .xlsx" },
                        "max_rows_per_sheet": { "type": "integer", "description": "Nombre max de lignes par feuille (défaut: 100)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_image",
                "description": "Analyse une image locale (.png, .jpg, .webp, .gif) via le modèle vision pour en lire le texte ou décrire le contenu.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier image" },
                        "question": { "type": "string", "description": "Question ou consigne d'analyse (optionnel)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "update_plan",
                "description": "Met à jour la checklist d'étapes visible en direct dans la console pendant le run.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "steps": {
                            "type": "array",
                            "description": "Liste complète et ordonnée des étapes",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "title": { "type": "string" },
                                    "status": { "type": "string", "enum": ["pending", "in_progress", "done", "failed", "skipped"] }
                                },
                                "required": ["title", "status"]
                            }
                        },
                        "note": { "type": "string", "description": "Note de progression optionnelle" }
                    },
                    "required": ["steps"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "ask_user",
                "description": "Met le run en pause pour poser une question ou demander une rectification à l'utilisateur en cas de doute ou de choix critique.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string", "description": "Question claire et précise pour l'utilisateur" },
                        "options": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Choix rapides proposés (optionnel, l'utilisateur peut aussi répondre librement)"
                        },
                        "context": { "type": "string", "description": "Contexte court expliquant pourquoi tu demandes (optionnel)" }
                    },
                    "required": ["question"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "spawn_subagent",
                "description": "Délègue une sous-tâche autonome à un sous-agent isolé (ex: recherche codebase, revue, écriture ciblée) et récupère son rapport.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "task": { "type": "string", "description": "Description précise de la sous-tâche et du résultat attendu" },
                        "role": { "type": "string", "description": "Rôle du sous-agent (ex: 'researcher', 'coder', 'reviewer')" },
                        "context": { "type": "string", "description": "Contexte utile à transmettre au sous-agent (optionnel)" },
                        "max_steps": { "type": "integer", "description": "Budget max d'étapes du sous-agent (défaut: 12, max: 25)" }
                    },
                    "required": ["task"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "eval_expr",
                "description": "Évalue de manière déterministe et sécurisée une expression mathématique, logique ou sur chaînes/listes (ex: '(a + b) * 1.2', 'len(items) > 3').",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "expression": { "type": "string", "description": "Expression à évaluer" },
                        "variables": { "type": "object", "description": "Variables nommées optionnelles (nombres, booléens, chaînes, listes)" }
                    },
                    "required": ["expression"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_scroll",
                "description": "Fait défiler la page web active dans le navigateur (down, up, top, bottom) et retourne le snapshot mis à jour.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "direction": { "type": "string", "enum": ["down", "up", "top", "bottom"], "description": "Direction du défilement (défaut: down)" },
                        "pixels": { "type": "integer", "description": "Distance en pixels pour up/down (défaut: 600)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_wait",
                "description": "Attend l'apparition d'un sélecteur CSS ou un délai (ms) dans l'onglet actif puis retourne le snapshot.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "selector": { "type": "string", "description": "Sélecteur CSS à attendre (optionnel)" },
                        "timeout_ms": { "type": "integer", "description": "Délai max en ms (défaut: 5000, max: 15000)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_eval",
                "description": "Exécute une expression JavaScript dans l'onglet actif du navigateur et retourne son résultat JSON.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "script": { "type": "string", "description": "Expression JavaScript à évaluer" }
                    },
                    "required": ["script"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "git_commit",
                "description": "Indexe les fichiers modifiés (ou une liste précise) et crée un commit Git local avec message.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "message": { "type": "string", "description": "Message de commit" },
                        "workdir": { "type": "string", "description": "Dossier du dépôt Git (défaut: '.')" },
                        "files": { "type": "array", "items": { "type": "string" }, "description": "Fichiers spécifiques à indexer (défaut: fichiers suivis modifiés via git add -u)" }
                    },
                    "required": ["message"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "git_branch",
                "description": "Liste, crée ou bascule sur une branche Git locale.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "create", "switch"], "description": "Action à effectuer (défaut: list)" },
                        "name": { "type": "string", "description": "Nom de la branche (requis pour create/switch)" },
                        "workdir": { "type": "string", "description": "Dossier du dépôt Git (défaut: '.')" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "check_diagnostics",
                "description": "Vérifie la compilation / les erreurs statiques d'un projet ou fichier (cargo check, tsc --noEmit, node --check, py_compile).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Dossier projet ou chemin de fichier (défaut: '.')" },
                        "kind": { "type": "string", "enum": ["auto", "rust", "ts", "js", "python"], "description": "Type de vérification (défaut: auto)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_pptx",
                "description": "Extrait le texte de chaque diapositive d'une présentation PowerPoint .pptx, triées par numéro de slide.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier .pptx" },
                        "max_chars": { "type": "integer", "description": "Nombre max de caractères retournés (défaut: 12000)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "zip_create",
                "description": "Compresse une liste de fichiers et/ou dossiers dans une archive .zip en préservant les chemins relatifs.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "source_paths": {
                            "type": "array",
                            "description": "Chemins absolus ou relatifs des fichiers et dossiers à compresser",
                            "items": { "type": "string" }
                        },
                        "output_zip": { "type": "string", "description": "Chemin de l'archive .zip à créer" }
                    },
                    "required": ["source_paths", "output_zip"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "zip_extract",
                "description": "Extrait une archive .zip dans un dossier cible. Toute entrée dangereuse (.. ou chemin absolu) fait échouer l'extraction avant écriture.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "zip_path": { "type": "string", "description": "Chemin de l'archive .zip" },
                        "dest_dir": { "type": "string", "description": "Dossier de destination (créé si absent)" }
                    },
                    "required": ["zip_path", "dest_dir"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "manage_task",
                "description": "Liste, inspecte ou arrête une tâche asynchrone lancée en arrière-plan par terminal_exec.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "status", "kill"], "description": "Action à effectuer sur les tâches de fond" },
                        "task_id": { "type": "string", "description": "Identifiant de la tâche (requis pour status et kill)" }
                    },
                    "required": ["action"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Crée ou remplace un fichier (crée automatiquement les dossiers parents). Utilise append=true pour ajouter à la fin.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier à écrire" },
                        "content": { "type": "string", "description": "Contenu texte complet à écrire ou ajouter" },
                        "append": { "type": "boolean", "description": "Si true, ajoute à la fin du fichier existant (défaut: false)" }
                    },
                    "required": ["path", "content"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "schedule_task",
                "description": "Liste, crée, active/désactive ou supprime une tâche agentique planifiée en UTC via expression cron (table scheduled_tasks).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "create", "toggle", "delete"], "description": "Opération sur le planificateur" },
                        "task_id": { "type": "string", "description": "Identifiant de la tâche (requis pour toggle et delete)" },
                        "name": { "type": "string", "description": "Nom court de la tâche (requis pour create)" },
                        "prompt": { "type": "string", "description": "Instruction exécutée à chaque déclenchement (requis pour create)" },
                        "cron_expr": { "type": "string", "description": "Expression cron UTC 5 champs ex: '0 8 * * 1-5' (requis pour create)" },
                        "project_id": { "type": "string", "description": "Identifiant de projet associé (optionnel pour create)" },
                        "is_active": { "type": "boolean", "description": "Nouvel état actif/inactif (requis pour toggle)" }
                    },
                    "required": ["action"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "pdf_merge",
                "description": "Fusionne plusieurs fichiers PDF existants en un seul document dans l'ordre fourni (zéro dépendance).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "inputs": { "type": "array", "items": { "type": "string" }, "description": "Chemins des PDF sources à fusionner dans l'ordre" },
                        "output": { "type": "string", "description": "Chemin du PDF fusionné à créer" }
                    },
                    "required": ["inputs", "output"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "pdf_split",
                "description": "Extrait et réordonne une sélection de pages (1-based, ex: '1-3,5') depuis un PDF vers un nouveau PDF.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "input": { "type": "string", "description": "Chemin du PDF source" },
                        "page_spec": { "type": "string", "description": "Pages 1-based à extraire, ex: '1-2,4' ou '3,1'" },
                        "output": { "type": "string", "description": "Chemin du PDF extrait à créer" }
                    },
                    "required": ["input", "page_spec", "output"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "pdf_crop",
                "description": "Recadre les pages d'un PDF au rectangle [x0, y0, x1, y1] en points PDF (72 pt = 1 pouce, origine en bas à gauche). Met à jour /MediaBox et /CropBox.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "input": { "type": "string", "description": "Chemin du PDF source" },
                        "x0": { "type": "number", "description": "Bord gauche en points PDF (>= 0)" },
                        "y0": { "type": "number", "description": "Bord bas en points PDF (>= 0)" },
                        "x1": { "type": "number", "description": "Bord droit en points PDF (> x0)" },
                        "y1": { "type": "number", "description": "Bord haut en points PDF (> y0)" },
                        "page_spec": { "type": "string", "description": "Optionnel : pages à recadrer (ex: '1-2' ou 'all', défaut: toutes)" },
                        "output": { "type": "string", "description": "Chemin du PDF recadré à créer" }
                    },
                    "required": ["input", "x0", "y0", "x1", "y1", "output"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "pdf_rotate",
                "description": "Pivote les pages d'un PDF (/Rotate) de 90, 180 ou 270 degrés. Toute autre valeur d'angle est rejetée explicitement (aucun fallback silencieux).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "input": { "type": "string", "description": "Chemin du PDF source" },
                        "degrees": { "type": "integer", "enum": [90, 180, 270], "description": "Angle de rotation en degrés (90, 180 ou 270)" },
                        "page_spec": { "type": "string", "description": "Optionnel : pages à pivoter (ex: '1-2' ou 'all', défaut: toutes)" },
                        "output": { "type": "string", "description": "Chemin du PDF tourné à créer" }
                    },
                    "required": ["input", "degrees", "output"]
                }
            }
        })
    ]
}

