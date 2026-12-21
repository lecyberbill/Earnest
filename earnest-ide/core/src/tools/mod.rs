pub mod fs;
pub mod search;
pub mod terminal;
pub mod web;
pub mod git;
pub mod diagnostics;
pub mod docs_read;
pub mod hitl;
pub mod tasks;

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
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        candidates.push(
            std::path::PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("agent-manager")
                .join("kb.db"),
        );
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

pub fn get_ide_tools_schemas() -> Vec<Value> {
    vec![
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Lit le contenu d'un fichier source avec numéros de lignes précis. Permet de paginer avec start_line et end_line.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin absolu ou relatif vers le fichier" },
                        "start_line": { "type": "integer", "description": "Ligne de début (base 1, optionnel)" },
                        "end_line": { "type": "integer", "description": "Ligne de fin (incluse, optionnel)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Modifie chirurgicalement un fichier : soit un remplacement unique (target -> replacement), soit plusieurs remplacements atomiques via 'edits': [{ target, replacement }].",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier à modifier" },
                        "target": { "type": "string", "description": "Le texte exact existant à remplacer (incluant espaces et indentations)" },
                        "replacement": { "type": "string", "description": "Le nouveau texte de remplacement" },
                        "edits": {
                            "type": "array",
                            "description": "Liste d'éditions atomiques (tout ou rien) à appliquer en un seul appel : [{ target, replacement }]",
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
                "name": "write_file",
                "description": "Crée un nouveau fichier source ou remplace intégralement un fichier existant.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Chemin du fichier à créer ou écraser" },
                        "content": { "type": "string", "description": "Contenu intégral du fichier (ou bloc à ajouter si append=true)" },
                        "append": { "type": "boolean", "description": "Si true, ajoute `content` à la fin du fichier existant (utile pour écrire un gros fichier en plusieurs morceaux)" }
                    },
                    "required": ["path", "content"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "grep_search",
                "description": "Effectue une recherche rapide par expression régulière à travers l'ensemble des fichiers du projet (respecte .gitignore).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Expression régulière ou texte recherché" },
                        "root_path": { "type": "string", "description": "Répertoire racine (défaut: répertoire courant)" },
                        "max_results": { "type": "integer", "description": "Nombre max de correspondances (défaut: 50)" }
                    },
                    "required": ["query"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "Explore et liste les fichiers du projet sous forme arborescente (ignore automatiquement .git et dossiers générés).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "root_path": { "type": "string", "description": "Chemin racine" },
                        "max_depth": { "type": "integer", "description": "Profondeur maximale de recherche" }
                    },
                    "required": ["root_path"]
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
                        "path": { "type": "string", "description": "Sous-répertoire optionnel (défaut: racine du workspace)" },
                        "max_files": { "type": "integer", "description": "Nombre max de fichiers listés (défaut: 25)" },
                        "max_symbols_per_file": { "type": "integer", "description": "Nombre max de symboles par fichier (défaut: 8)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "atlas_query",
                "description": "Interroge l'Atlas LSP réel (rust-analyzer, pyright, typescript-language-server, etc.) pour obtenir la carte exacte d'un fichier (symboles, types, plages de lignes), la signature/doc (hover), la définition ou toutes les références dans le projet avant de lire avec read_file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["file", "hover", "definition", "references"],
                            "description": "Type de requête Atlas : 'file' (liste hiérarchique des symboles et lignes, défaut), 'hover' (type et doc), 'definition' (aller à la définition), 'references' (tous les appels/usages)."
                        },
                        "path": { "type": "string", "description": "Chemin absolu ou relatif du fichier source" },
                        "query": { "type": "string", "description": "Filtre optionnel sur le nom des symboles (pour action='file')" },
                        "line": { "type": "integer", "description": "Numéro de ligne 1-based (requis pour hover, definition, references)" },
                        "column": { "type": "integer", "description": "Numéro de colonne 1-based (optionnel, défaut: 1)" }
                    },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "finish_task",
                "description": "Clôture officiellement la tâche en cours et livre le bilan final à l'utilisateur. Appelle cet outil UNIQUEMENT quand tout le travail demandé est terminé et vérifié. Les réponses sans appel d'outil sont réservées aux échanges ou questions à l'utilisateur.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "summary": { "type": "string", "description": "Bilan final complet et factuel (fichiers modifiés, commandes exécutées, résultats observés)." }
                    },
                    "required": ["summary"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "terminal_exec",
                "description": "Exécute une commande terminal (cargo, git, python, npm, tests) sur la machine hôte.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "La commande shell à exécuter" },
                        "timeout_sec": { "type": "integer", "description": "Délai limite en secondes (défaut: 60)" }
                    },
                    "required": ["command"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Méta-recherche web parallèle sans API key (DuckDuckGo, Bing RSS, HackerNews Algolia, GitHub Repos, crates.io, Wikipedia) avec fusion RRF et déduplication.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Mots-clés de recherche" },
                        "max_results": { "type": "integer", "description": "Nombre max de résultats" }
                    },
                    "required": ["query"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "fact_check",
                "description": "Recherche web 1-shot style GhostQuery : méta-recherche parallèle + deep-fetch Markdown des top URLs + synthèse RAG factuelle par le LLM local/actif. Économise des tours et des tokens.",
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
                "description": "Télécharge et extrait le texte propre d'une page web HTTP/HTTPS (documentation, spécification, article).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "URL complète HTTP ou HTTPS à lire" },
                        "max_chars": { "type": "integer", "description": "Limite de caractères retournés (défaut: 6000)" }
                    },
                    "required": ["url"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "ask_user_question",
                "description": "Pose une question courte et directe à l'utilisateur uniquement lorsque la demande présente une ambiguïté fonctionnelle majeure empêchant d'implémenter sans deviner, puis interrompt proprement le run en attendant sa réponse.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string", "description": "Question concise et ciblée posée à l'utilisateur" },
                        "options": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Choix courts proposés à l'utilisateur (optionnel, 2 à 4 options)"
                        }
                    },
                    "required": ["question"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "store_memory",
                "description": "Enregistre une information pérenne dans la mémoire du projet (décision d'architecture, règle, préférence, bug récurrent).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "description": "Clé unique mémorisable (ex: 'auth_architecture', 'db_convention')" },
                        "content": { "type": "string", "description": "Contenu détaillé à mémoriser" },
                        "scope": { "type": "string", "description": "'project' pour persister pour tout le projet, ou 'session' pour la session courante" }
                    },
                    "required": ["key", "content"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "recall_memory",
                "description": "Rappelle une information enregistrée dans la mémoire du projet ou de la session.",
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
                "name": "recall_recent_runs",
                "description": "Consulte ou recherche dans l'historique des runs passés et leurs traces (outils, erreurs, réponses) pour ce projet.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Mot-clé optionnel pour filtrer les runs/traces" },
                        "limit": { "type": "integer", "description": "Nombre max de runs à retourner (défaut: 5, max: 20)" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "invoke_subagent",
                "description": "Délègue une sous-tâche spécialisée à un agent autonome secondaire pour isoler le contexte (ex: recherche documentaire approfondie, exploration de code complexe ou validation de tests). Retourne le rapport de synthèse du sous-agent.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "role": { "type": "string", "description": "Rôle du sous-agent (ex: 'Code Explorer', 'Test Runner', 'API Researcher')" },
                        "task": { "type": "string", "description": "Instruction précise et objectif clair assigné au sous-agent" },
                        "readonly": { "type": "boolean", "description": "Si true (recommandé pour exploration), le sous-agent a accès uniquement aux outils de recherche/lecture" },
                        "model": { "type": "string", "description": "Modèle ou provider cible optionnel (ex: 'local', 'ollama', 'lmstudio', 'deepseek', ou nom d'un backend configuré). Si omis, hérite du modèle parent." }
                    },
                    "required": ["role", "task"]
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
                "description": "Enregistre une découverte, un bug résolu ou un piège évité dans la base de connaissances d'expérience (BCPE) pour qu'il ne se reproduise plus jamais (particulièrement crucial pour les technos de niche).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "product_id": { "type": "string", "description": "Identifiant du produit (ex: 'earnest')" },
                        "subject_key": { "type": "string", "description": "Clé slug unique du sujet (ex: 'monaco-webworker-blob', 'powershell-pipe-syntax')" },
                        "kind": { "type": "string", "description": "Type d'entrée: 'piege' (bug/comportement inattendu), 'regle' (bonne pratique/contrainte), 'catalogue' (description d'API)" },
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
                "name": "register_hook",
                "description": "Enregistre un hook automatique dans `.ide/hooks.json` déclenché sur un événement ('pre_run', 'post_write_code', 'on_run_complete').",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "event": { "type": "string", "description": "Événement déclencheur : 'pre_run', 'post_write_code' ou 'on_run_complete'" },
                        "command": { "type": "string", "description": "Commande shell à exécuter automatiquement (ex: 'cargo fmt --check')" }
                    },
                    "required": ["event", "command"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "list_hooks",
                "description": "Liste tous les hooks configurés dans `.ide/hooks.json`.",
                "parameters": { "type": "object", "properties": {} }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "remove_hook",
                "description": "Supprime un hook de `.ide/hooks.json`.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "event": { "type": "string", "description": "Événement : 'pre_run', 'post_write_code' ou 'on_run_complete'" },
                        "command": { "type": "string", "description": "Commande exacte à retirer" }
                    },
                    "required": ["event", "command"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "register_slash_command",
                "description": "Crée ou met à jour une commande slash personnalisée `/mafonction` dans `.ide/commands.json` (exécutable par l'utilisateur dans le chat IDE).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Nom de la commande sans '/' (lettres, chiffres, '-' ou '_', ex: 'audit', 'test_rapide')" },
                        "description": { "type": "string", "description": "Courte description affichée dans /commands" },
                        "kind": { "type": "string", "description": "'prompt' (expanse un template vers l'agent) ou 'shell' (exécute directement la commande sans LLM)" },
                        "template": { "type": "string", "description": "Template de prompt ou commande shell ; peut contenir `{{args}}` pour les arguments passés après `/nom`" }
                    },
                    "required": ["name", "kind", "template"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "list_slash_commands",
                "description": "Liste les commandes slash intégrées (`/recall`, `/commands`, `/help`) et personnalisées (`.ide/commands.json`).",
                "parameters": { "type": "object", "properties": {} }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "remove_slash_command",
                "description": "Supprime une commande slash personnalisée de `.ide/commands.json`.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Nom de la commande à supprimer (avec ou sans '/')" }
                    },
                    "required": ["name"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "spawn_subagent",
                "description": "Délègue une sous-tâche d'exploration, d'audit BCPE, d'inspection de tests ou de revue en lecture seule à un sous-agent dédié, avec persistance dans le bus `earnest-subagent-bus`.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "role": { "type": "string", "description": "Rôle du sous-agent (ex: 'Codebase Researcher', 'KB Auditor')" },
                        "kind": { "type": "string", "description": "Type lecture seule : 'research', 'kb_auditor', 'test_inspector' ou 'reviewer'" },
                        "prompt": { "type": "string", "description": "Mission claire et autonome à accomplir en lecture seule" },
                        "max_steps": { "type": "integer", "description": "Budget maximal d'étapes (1 à 16, défaut: 8)" }
                    },
                    "required": ["role", "kind", "prompt"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "spawn_subagents_batch",
                "description": "Délègue plusieurs sous-tâches LECTURE SEULE en parallèle borné (max 2 en local, 4 en cloud), avec annulation propre sur Stop.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "tasks": {
                            "type": "array",
                            "description": "Liste des tâches lecture seule à exécuter en parallèle",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "role": { "type": "string", "description": "Rôle du sous-agent" },
                                    "kind": { "type": "string", "description": "'research', 'kb_auditor', 'test_inspector' ou 'reviewer'" },
                                    "prompt": { "type": "string", "description": "Mission autonome en lecture seule" },
                                    "max_steps": { "type": "integer", "description": "Budget d'étapes (1-16, défaut 8)" }
                                },
                                "required": ["role", "kind", "prompt"]
                            }
                        }
                    },
                    "required": ["tasks"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "delegate_worker_batch",
                "description": "Mode 2 uniquement : exécute plusieurs workers d'écriture ISOLÉS chacun dans son worktree Git shadow dédié, limités à leurs owned_paths, vérifie, puis fusionne séquentiellement les diffs valides.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "tasks": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "role": { "type": "string" },
                                    "prompt": { "type": "string", "description": "Mission d'écriture autonome" },
                                    "owned_paths": {
                                        "type": "array",
                                        "items": { "type": "string" },
                                        "description": "Chemins relatifs EXCLUSIFS que ce worker a le droit de modifier (au moins 1)"
                                    },
                                    "max_steps": { "type": "integer", "description": "Budget d'étapes (1-24, défaut 12)" }
                                },
                                "required": ["role", "prompt", "owned_paths"]
                            }
                        }
                    },
                    "required": ["tasks"]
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
                "description": "Déplace ou renomme un fichier (crée les dossiers parents de destination si besoin).",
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
                "name": "eval_expr",
                "description": "Évalue de manière déterministe et sécurisée une expression mathématique, logique ou sur chaînes/listes.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "expression": { "type": "string", "description": "Expression à évaluer" },
                        "variables": { "type": "object", "description": "Variables nommées optionnelles" }
                    },
                    "required": ["expression"]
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
                "description": "Extrait le texte structuré d'un document Word .docx.",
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
                "name": "read_image",
                "description": "Analyse une image locale (.png, .jpg, .webp, .gif) via le modèle vision.",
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
                "name": "browser_open",
                "description": "Ouvre une URL dans Edge/Chrome (CDP), attend le rendu JS et renvoie le snapshot DOM numéroté.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "URL HTTP/HTTPS à ouvrir" },
                        "visible": { "type": "boolean", "description": "true pour afficher la fenêtre (défaut: false)" }
                    },
                    "required": ["url"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_click",
                "description": "Clique sur un élément ([ref_id] ou sélecteur CSS) dans l'onglet actif.",
                "parameters": {
                    "type": "object",
                    "properties": { "target": { "type": "string", "description": "ref_id ou sélecteur CSS" } },
                    "required": ["target"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_type",
                "description": "Saisit du texte dans un champ ([ref_id] ou sélecteur CSS) dans l'onglet actif.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string" },
                        "text": { "type": "string" },
                        "submit": { "type": "boolean" }
                    },
                    "required": ["target", "text"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_scroll",
                "description": "Fait défiler la page active (down, up, top, bottom) et retourne le snapshot.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "direction": { "type": "string", "enum": ["down", "up", "top", "bottom"] },
                        "pixels": { "type": "integer" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_wait",
                "description": "Attend un sélecteur CSS ou un délai (ms) dans l'onglet actif.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "selector": { "type": "string" },
                        "timeout_ms": { "type": "integer" }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_eval",
                "description": "Exécute une expression JavaScript dans l'onglet actif et retourne son résultat JSON.",
                "parameters": {
                    "type": "object",
                    "properties": { "script": { "type": "string" } },
                    "required": ["script"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_screenshot",
                "description": "Capture une image PNG de la page courante vers le chemin indiqué.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "browser_close",
                "description": "Ferme proprement la session navigateur active.",
                "parameters": { "type": "object", "properties": {} }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "update_plan",
                "description": "Met à jour la checklist d'étapes visible en direct dans l'IDE pendant le run.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "steps": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "title": { "type": "string" },
                                    "status": { "type": "string", "enum": ["pending", "in_progress", "done", "failed", "skipped"] }
                                },
                                "required": ["title", "status"]
                            }
                        },
                        "note": { "type": "string" }
                    },
                    "required": ["steps"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "ask_user",
                "description": "Met le run en pause en direct pour demander une précision ou un arbitrage à l'utilisateur sans interrompre le run.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string" },
                        "options": { "type": "array", "items": { "type": "string" } },
                        "context": { "type": "string" }
                    },
                    "required": ["question"]
                }
            }
        })
    ]
}

pub fn get_governance_tools_schemas() -> Vec<Value> {
    vec![
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "write_code",
                "description": "Applique un patch de code sur le projet (mono-fichier via target_file+patch, ou multi-fichiers atomique via files). Le patch est immédiatement testé contre les sondes d'invariants dans un environnement isolé (shadow sandbox git worktree) avant d'être validé.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target_contract_id": { "type": "string", "description": "Identifiant du contrat d'invariant satisfait (ex: 'contract_allocator', 'C1')" },
                        "target_file": { "type": "string", "description": "Fichier source cible (mode mono-fichier)" },
                        "patch": { "type": "string", "description": "Diff unifié ou contenu complet à écrire (mode mono-fichier)" },
                        "target": { "type": "string", "description": "Bloc exact à remplacer dans target_file (édition ciblée, alternatif à patch)" },
                        "replacement": { "type": "string", "description": "Nouveau bloc de remplacement (utilisé avec target ou start_line/end_line)" },
                        "start_line": { "type": "integer", "description": "Première ligne (1-based, inclusive) à remplacer dans target_file (avec end_line + replacement)" },
                        "end_line": { "type": "integer", "description": "Dernière ligne (1-based, inclusive) à remplacer dans target_file" },
                        "edits": {
                            "type": "array",
                            "description": "Plusieurs éditions ciblées sur target_file en un seul appel : [{ target, replacement }] ou [{ start_line, end_line, replacement }]",
                            "items": { "type": "object" }
                        },
                        "append": { "type": "boolean", "description": "Si true, ajoute `patch` à la fin du fichier existant au lieu de l'écraser" },
                        "stage_only": { "type": "boolean", "description": "Si true, écrit dans le shadow worktree sans lancer les sondes (permet d'écrire fichier par fichier avant la validation finale)" },
                        "files": {
                            "type": "array",
                            "description": "Liste de fichiers à écrire atomiquement en une seule validation shadow (mode multi-fichiers)",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "target_file": { "type": "string", "description": "Chemin du fichier cible" },
                                    "patch": { "type": "string", "description": "Contenu complet ou diff unifié" },
                                    "target": { "type": "string", "description": "Bloc exact à remplacer (édition ciblée)" },
                                    "replacement": { "type": "string", "description": "Nouveau bloc de remplacement" },
                                    "start_line": { "type": "integer", "description": "Première ligne (1-based) à remplacer" },
                                    "end_line": { "type": "integer", "description": "Dernière ligne (1-based) à remplacer" },
                                    "edits": { "type": "array", "items": { "type": "object" }, "description": "Éditions ciblées multiples sur ce fichier" }
                                },
                                "required": ["target_file"]
                            }
                        }
                    },
                    "required": ["target_contract_id"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "add_invariant",
                "description": "Ajoute ou met à jour UN contrat d'invariant dans .ide/invariants.json en Mode 3 Architecture (formulaire plat recommandé pour les modèles locaux). Appelle-le une fois par contrat puis termine par request_architecture_review.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "Identifiant court du contrat (ex: C1, C2)" },
                        "title": { "type": "string", "description": "Titre court du contrat" },
                        "statement": { "type": "string", "description": "Exigence précise et vérifiable du contrat" },
                        "target_file": { "type": "string", "description": "Fichier cible concerné (ex: limiter.py, src/lib.rs)" },
                        "test_query": { "type": "string", "description": "Nom ou motif du test vérifiant ce contrat" },
                        "runner": { "type": "string", "description": "Runner de sonde : 'cargo_test' (recommandé : exécute les tests unitaires/d'intégration Rust/Python/Node filtrés par test_query) ou 'static' (vérifie la présence littérale des symboles/identifiants de test_query dans target_file, ou zero_dep sur Cargo.toml)" },
                        "criticality": { "type": "string", "description": "Criticité : high, medium, low (défaut: high)" }
                    },
                    "required": ["id", "title", "statement", "target_file", "test_query"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "submit_invariants",
                "description": "Définit ou met à jour la proposition formelle d'invariants (spécification, contrats, sondes de test) dans .ide/invariants.json en Mode 3 Architecture.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "invariants": {
                            "type": "object",
                            "description": "Structure complète des invariants (schema_version, project_id, contracts avec probes, target_file, symbols, criticality)"
                        }
                    },
                    "required": ["invariants"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "request_architecture_review",
                "description": "Demande une validation humaine formelle de l'architecture et des invariants spécifiés (Mode 3). Interrompt la boucle d'exécution en attendant l'accord de l'utilisateur pour sceller le contrat cryptographique (SHA-256) et basculer en Mode 2 Contraint.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "summary": { "type": "string", "description": "Résumé exécutif clair de l'architecture proposée et des contrats" },
                        "invariants_hash": { "type": "string", "description": "Optionnel : hash SHA-256 calculé automatiquement par l'IDE à partir de .ide/invariants.json si omis" }
                    },
                    "required": ["summary"]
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
                        "path": { "type": "string", "description": "Sous-répertoire optionnel (défaut: racine du workspace)" },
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
                "name": "query_invariants",
                "description": "Consulte les invariants et signatures publiques d'un module spécifique du projet sans saturer la fenêtre de contexte.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target_file_or_symbol": { "type": "string", "description": "Chemin de fichier ou symbole à inspecter" }
                    },
                    "required": ["target_file_or_symbol"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "request_contract_mutation",
                "description": "Sollicite une modification du contrat d'invariants scellé auprès de l'IDE et du développeur suite à une découverte technique ou un refactoring indispensable.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target_contract_id": { "type": "string", "description": "Identifiant du contrat à muter" },
                        "initiator": { "type": "string", "enum": ["developer_request", "agent_bottleneck"], "description": "Initiateur de la demande" },
                        "reason": { "type": "string", "description": "Justification technique détaillée" },
                        "diff": { "type": "string", "description": "Diff unifié à appliquer sur invariants.json" },
                        "updated_probes": {
                            "type": "array",
                            "items": { "type": "object" },
                            "description": "Nouvelles sondes ou sondes modifiées (optionnel)"
                        }
                    },
                    "required": ["target_contract_id", "initiator", "reason", "diff"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "report_checkpoint_status",
                "description": "Exécuté obligatoirement après 3 échecs consécutifs sur une sonde. Fournit l'autopsie d'erreur et la stratégie avant d'obtenir l'autorisation de continuer.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "failed_probe_id": { "type": "string", "description": "Identifiant de la sonde en échec" },
                        "consecutive_failures": { "type": "integer", "description": "Nombre d'échecs consécutifs constatés" },
                        "root_cause_analysis": { "type": "string", "description": "Explication technique détaillée de la cause racine des 3 échecs passés" },
                        "next_attempt_strategy": { "type": "string", "description": "Ce qui sera fait différemment au 4e essai pour garantir la conformité" },
                        "request_type": { "type": "string", "enum": ["authorize_retry_4", "need_human_help", "suggest_contract_mutation"], "description": "Type de requête transmise à l'humain" }
                    },
                    "required": ["failed_probe_id", "root_cause_analysis", "next_attempt_strategy", "request_type"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "shadow_check",
                "description": "Exécute rapidement `cargo check` / `cargo clippy` / `cargo test` / `node --test` / `pytest` dans `.ide/shadow_worktree` sans fusionner ni consommer le budget d'échecs des sondes. Idéal pour vérifier compilation, lints clippy et tests après `write_code(..., stage_only: true)` avant `shadow_validate_and_merge`.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "filter": { "type": "string", "description": "Nom de test ou fichier optionnel à filtrer" },
                        "check_only": { "type": "boolean", "description": "Si true (Rust), exécute uniquement `cargo check --all-targets` sans lancer les tests (défaut: false)" },
                        "clippy": { "type": "boolean", "description": "Si true (Rust), exécute `cargo clippy --all-targets -- -D warnings` dans shadow_worktree sans pénalité (défaut: false)" },
                        "manifest_path": { "type": "string", "description": "Chemin relatif optionnel du Cargo.toml à cibler (ex: 'crates/earnest-pdf/Cargo.toml'). Sinon auto-détecté depuis les fichiers stagés." }
                    }
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "shadow_copy",
                "description": "Copie directement un fichier vers une nouvelle destination dans `.ide/shadow_worktree` sans charger son contenu dans le contexte LLM (économise les tokens et évite les erreurs de recopie).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "from_path": { "type": "string", "description": "Chemin relatif source (cherché dans shadow_worktree puis workspace)" },
                        "to_path": { "type": "string", "description": "Chemin relatif destination dans shadow_worktree" }
                    },
                    "required": ["from_path", "to_path"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "shadow_validate_and_merge",
                "description": "Valide les fichiers déjà stagés dans `.ide/shadow_worktree` contre le contrat scellé et `project-integrity-gate`, puis les matérialise directement dans le projet réel sans réécrire aucun code (coût token nul).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "target_contract_id": { "type": "string", "description": "Identifiant du contrat d'invariants à valider (ex: C1)" },
                        "target_file": { "type": "string", "description": "Fichier cible optionnel (défaut: target_file du contrat)" }
                    },
                    "required": ["target_contract_id"]
                }
            }
        }),
        serde_json::json!({
            "type": "function",
            "function": {
                "name": "ask_architect",
                "description": "Escalade un blocage ou une erreur persistante (Mode 2 ou Mode 1 Phase 2) vers le modèle Architecte configuré dans LLM Choose pour obtenir un diagnostic précis et les étapes de correction sans écrire de code à ta place.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "problem": { "type": "string", "description": "Description concise du blocage" },
                        "error_output": { "type": "string", "description": "Sortie d'erreur exacte (stacktrace, pytest, cargo, clippy)" },
                        "tried": { "type": "string", "description": "Ce qui a déjà été tenté" }
                    },
                    "required": ["problem"]
                }
            }
        })
    ]
}


