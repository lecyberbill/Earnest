# ATLAS - Earnest

## 1. Vision & Architecture
Écosystème agentique modulaire local-first sans dépendance cloud obligatoire.
- **Earnest Cockpit (Port 8080)** : Tableau de bord de supervision et d'orchestration agentique run-to-completion, gouverné par 10 invariants stricts validés en permanence (`tests/validate_invariants.py`).
- **Earnest IDE (Port 8090 & Desktop Tauri)** : Environnement de développement intégré professionnel haute performance (Rust natif + Monaco Editor officiel Zéro-Build).
- **Cycle de vie** : Éphémère (Run-to-completion, exit code 0) pour les agents, serveurs locaux à la demande.
- **Persistance** : SQLite (`~/.local/share/agent-manager/data.db`) avec moteur de recherche plein texte (FTS5) et table `memories`.
- **Ordonnancement** : Délégué à l'OS (`schtasks.exe` sous Windows, `cron` sous Linux/macOS).
- **UI** : Vanilla HTML5, CSS moderne natif (Grid/Flexbox/Nesting), Web Components (Custom Elements sans étape de build, 100% Zéro-Build).
- **Backend LLM & Routeur** : Routeur unifié multi-fournisseurs (DeepSeek, LM Studio, Ollama, OpenAI, vLLM) avec bascule automatique et gestion dynamique des clés API.

## 2. Topologie des Composants

### A. Earnest Cockpit (`earnest-core/` & `ui/`)
- `earnest-core/` : Binaire Rust natif central (`earnest-core.exe`, port 8080)
  - `src/db/` : Schéma SQLite, gestion des connexions WAL, persistance des sessions et mémoires.
  - `src/tools/` : Primitives fondamentales (`store_memory`, `recall_memory`, `sandbox_exec`, `register_tool`, `web_search` via Bing RSS + Wikipedia, `create_artifact` avec `mirrored_path`).
  - `src/mcp/` : Serveur **MCP JSON-RPC 2.0 stdio** (`--mcp`) exposant `earnest_run`, `earnest_probe_models`, `earnest_store_memory`, `earnest_recall_memory`, `earnest_list_runs`.
  - `src/engine/` : Boucle ReAct run-to-completion (`--max-steps 24` + recrédit `+8`, `[ANTI-STALL]`, compaction `60 000` chars, `detect_runtime_environment()` dynamique, cache `OnceLock` persistant, intégration BCPE `kb_list_products`/`kb_search`/`kb_propose` via `resolve_kb_db_path()`).
  - `src/llm/` : Client HTTP (timeout 300 s, `"think": false` sur Ollama, `stream-cleaner` pour séparer `<thought>`/`<think>`, `parse_tool_args_with_repair` via `json-repair`) et routeur multi-modèles avec `--provider`.
  - `src/server/` : Serveur HTTP minimaliste servant le Cockpit UI, l'API REST et les endpoints WFL (`/api/workflows`, `/detail`, `/validate`, `/save`, `/action`).
- `ui/` : Interface Web Cockpit Vanilla (HTML5/CSS3/ES6 sans npm ni bundler)
  - Composants : Console d'exécution en flux SSE, grille de mémoires, planificateur OS, tableau de bord de santé machine, **Studio Visuel WFL 3 panneaux** (`workflow-studio.js` + `workflows-view.js`, style Fortra Automate, 17 actions, branches `Then/Else` & `For Each`, bascule Visuel ↔ YAML), et rendu Markdown sécurisé (`markdown.js`).

### B. Earnest IDE (`earnest-ide/`)
- `earnest-ide/core/` : Cœur serveur Rust natif (`earnest-ide-core.exe`, port 8090)
  - `src/engine/react.rs` : Moteur ReAct copilote avec support des sous-agents spécialisés (`invoke_subagent`).
  - `src/tools/` : Suite d'outils de développement avancés :
    - `fs` : Lecture paginée (`read_file`), écriture (`write_file`), édition chirurgicale (`edit_file`).
    - `search` : Recherche Regex multithreadée (`grep_search` via `ignore::WalkBuilder`) et arborescence (`list_files`).
    - `terminal` : Multi-terminaux interactifs sécurisés (`terminal_exec`).
    - `git` : Contrôle de source Git intégré (status, diff, commit).
    - `diagnostics` : Analyse statique et linter en temps réel (`cargo check`).
    - `memories` : Mémoire de projet RAG et injection automatique dans le prompt ReAct.
  - `src/lsp/client.rs` : Client **LSP générique JSON-RPC 2.0** (stdio `Content-Length`) avec catalogue intégré de 12 langages (`rust`, `python`, `typescript`, `javascript`, `go`, `c`, `cpp`, `toml`, `yaml`, `json`, `html`, `css`), détection dans le `PATH`, installation en un clic, diagnostics temps réel et Atlas LSP (`document_symbols`, `hover`, `definition`, `references`, `infer_identifier_col`, routes `/api/ide/lsp/*` + `/api/ide/atlas/file` & `/api/ide/atlas/refs`).
  - `atlas_query` (`src/tools/mod.rs`, `src/engine/react.rs`) : Outil read-only exposant l'Atlas LSP (`file`, `hover`, `definition`, `references`) à tous les modes de gouvernance (`Normal`, `Architecture`, `Constrained`) et aux sous-agents.
- `earnest-ide/ui/` : Interface IDE professionnelle Zéro-Build (ES Modules natifs)
  - **Monaco Editor** : Bibliothèque Monaco complète officielle AMD intégrée en statique avec prise en charge Web Worker par Blob URL.
  - **Monaco Diff Editor** : Comparateur de code côte à côte.
  - **Modules JS** : `js/app.js` (orchestrateur + `renderSafeMarkdown`), `js/components/kb-view.js` (BCPE avec création produits, filtres et suppression), `js/features/monaco-lsp.js` (providers LSP + marqueurs `setModelMarkers`), `js/features/atlas-panel.js` (panneau **Atlas Code LSP** `#view-atlas` avec filtrage des symboles, hover et références cliquables), `js/features/lsp-settings.js` (catalogue LSP & bannière auto-install), `js/features/file-watcher.js`, `js/i18n.js` (couverture EN/FR complète).
  - **Panneaux & Vues** : Explorateur dynamique avec dossiers extensibles/repliables, recherche globale (`Ctrl+Shift+F`), palette de commandes (`Ctrl+P`), édition IA inline (`Ctrl+K`), panneau de préférences, catalogue LSP et gestionnaire de modèles CRUD.
- `earnest-ide/src-tauri/` : Wrapper application de bureau native ultra-légère (Rust + Webview2).

### C. Référentiel & Invariants
- `invariants.json` : Spécification formelle des 10 règles fondamentales (INV-01 à INV-10).
- `tests/validate_invariants.py` : Script de certification continue garantissant la conformité stricte à 100%.



### D. Crates Utilitaires Zéro-Dépendance intégrés à `earnest-ide/core` (2026-11-15 → 2026-11-17)
- `context-trimmer` (`D:\Projet\context-trimmer`) : Troncature bornée des sorties d'outils (`truncate_tool_output`, limite 16 000 chars) et gestion du budget de contexte dans `react.rs`.
- `tool-output-cache` (`D:\Projet\tool-output-cache`) : Cache LRU persistant (`OnceLock`, `ToolCache::new(128)`) pour `read_file`, `list_files`, `grep_search`, avec normalisation des chemins et invalidation ciblée sur `write_code`, `edit_file`, `write_file`.
- `retry-budget` (`D:\Projet\retry-budget`) : Circuit-breaker à fenêtre glissante (`RetryBudget::new(10, 5)`) protégeant les appels `LLMRouter::chat_completion_with_fallback`.
- `json-repair` (`D:\Projet\json-repair`) : Réparation chirurgicale et totale de JSON malformés/tronqués (BOM, fences Markdown, extraction hors prose, automate LIFO, validateur strict RFC 8259 itératif jusqu'à 100k niveaux). Intégré dans `earnest-ide/core/src/llm/client.rs` (`parse_tool_args_with_repair`).

### E. Optimisations du Moteur ReAct & Gouvernance (`earnest-ide/core/src/engine/react.rs`, `governance/shadow.rs`, `llm/client.rs`)
- **Mode 3 (Spec-First)** : Outil `add_invariant` (formulaire plat) + auto-healing dans `submit_invariants` (conversion automatique des `probes` chaînes vers `ProbeSpec`, normalisation `runner`/`probe_id`).
- **Mode 2 (Shadow Worktree)** : `write_code` supporte le mode multi-fichiers atomique (`files[]`), `stage_only: true`, la validation directe sans patch, et l'édition ciblée (`target` + `replacement`) avec lecture prioritaire dans `shadow_worktree` ; synchronisation `git status --porcelain -uall` (nouveaux dossiers `src/`/`tests/` inclus) et fusion complète des fichiers stagés.
- **Streaming & Résilience** : Streaming SSE complet (Ollama + OpenAI/DeepSeek) avec `CANCEL_LLM`, sélecteur dynamique d'effort (`#chat-effort-select`), bouton Stop (`#btn-agent-stop`), `empty_tool_nudges` consécutif (réinitialisé à chaque appel d'outil), pré-chargement tour 0 (`!has_history`), exécution parallèle read-only (`std::thread::scope`), détection `[ANTI-LOOP]`, `/recall` et `recall_recent_runs`.

### F. Suite Complète des Crates, Outils & Garde-fous Harness (2026-11-26 → 2026-11-30)
- **30 crates modulaires (`crates/`)** :
  - *Génération native sans Python* : `earnest-pdf` (PDF 1.4 A4, `WinAnsiEncoding`, `xref` exact, liens `/URI`, TOC, JPEG `/DCTDecode`, `#![forbid(unsafe_code)]`, 0 dep), `earnest-svg` (10 modes : `bar`, `line`, `pie`, `donut`, `gauge`, `scatter`, `diagram` avec courbes de Bézier, plus les infographies auto-adaptatives `timeline`, `kpi_grid`, `layers`, 0 dep), `earnest-office` (`.docx`, `.xlsx`, `.pptx`), `earnest-browser`, `earnest-db`, `earnest-subagent-bus`.
  - *Code, Patch & Résilience* : `symbol-index`, `js-syntax-check`, `atomic-patch`, `glob-ignore`, `json-repair`, `stream-cleaner`, `context-trimmer`, `token-compactor`, `loop-detector`, `retry-budget`, `circuit-guard`, `react-resilience`, `tool-output-cache`.
  - *Sécurité & Infra* : `tool-guard`, `shell-guard`, `log-sanitizer`, `dotenv-shield`, `chromatix-vault`, `kv-wal-engine`, `lockfree-ring`, `agent-scheduler`, `cron-pulse`, `expr-eval`, `web-reader`.
- **30 outils natifs & Harness `earnest-core`** :
  - `post_edit_check` automatique après `edit_file` (`.js`/`.html`/`.json`/`.py`/`.rs`) + sauvegarde d'instantané pré-édition (`restore_snapshot`).
  - `read_symbol` (lecture chirurgicale via `symbol-index`), `git_status`, `git_diff`, `git_rollback`.
  - `verify_tests` + **`diff_integrity_guard`** (détection de suppression d'assertions / `#[ignore]` / `.skip(`) + Stop-Hook en `goal_mode` + **Reçu de preuve déterministe (`RunReceipt`)** + mémoire épisodique auto-cicatrice (`MemoryService`).
  - Endpoint binaire `/api/artifacts/raw` + aperçu PDF `<iframe>` et aperçu vectoriel `.svg` dans `ui/js/components/artifacts-view.js`.
- **Gouvernance `earnest-ide`, `earnest-bcpe` & `earnest-wf-engine`** :
  - `earnest_gov_mcp` (6 outils MCP) + correctif `merge_to_workspace` ignorant `.ide/`.
  - **Hooks & Commandes Slash programmables (`earnest-ide`)** : `.ide/hooks.json` (`pre_run`, `post_write_code`, `on_run_complete`) et `.ide/commands.json` (`/mafonction`, `/commands`, `/help`, modes `prompt` et `shell` 0-token), pilotables par le modèle via `register_hook`, `list_hooks`, `remove_hook`, `register_slash_command`, `list_slash_commands`, `remove_slash_command`.
  - `earnest-bcpe` (11 outils MCP `kb_*`, `kb.db`, versioning optimiste & `kb_stats`).
  - `earnest-wf-engine` (moteur WFL : `wfl_get_grammar`, `wfl_validate`, `wfl_save_draft`, `wfl_seal`, `wfl_run`, `wfl_inspect_run`, `wfl_list_workflows`, `wfl_set_enabled`, `wfl_set_folder`, `wfl_set_cron`, `wfl_list_runs`).
