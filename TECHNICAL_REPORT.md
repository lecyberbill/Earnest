# TECHNICAL_REPORT — Relais de session (`Hernest` / `earnest-ide`)

**Date :** 2026-12-20<br>
**Dernier commit code :** `e258c54` (`origin/master`, avant ce correctif)

## État actuel
- **Correctif anti-freeze UI streaming (`earnest-ide/ui`)** :
  - `js/app.js` : boucle SSE time-slicée (~12 ms), parsing `\r\n` et `data:` multi-lignes, buffer borné à 4 Mo, `reader.cancel()` dans `finally` ; streaming token borné (2 spans, 6 000 chars, flush 80 ms) sans requête DOM par token ; auto-scroll conditionnel ; URL de flux via `window.__EARNEST_IDE_API__` ; 2e PTY `EventSource` lazy ; `pollIdeLogs` actif uniquement sur l'onglet Logs.
  - Arborescence : construction DOM sûre (noms échappés), cap 1 000 entrées/dossier, timeout de fetch 8 s + bouton Réessayer, rechargement différé pendant un run, récupération d'expansion si l'arbre est remplacé.
  - `index.html` : containment CSS (`#agent-chat-stream`, `#tree-root`, `.live-token-stream`) et `overflow-wrap:anywhere`.
- **Atlas Code LSP intégré dans `earnest-ide`** (commits `afd380d`, `b380c97`, `0b0aa4c`) :
  - **Backend (`earnest-ide/core`)** :
    - `src/lsp/client.rs` : `hierarchicalDocumentSymbolSupport: true`, `LspManager::document_symbols`, `LspManager::references`, `detect_lang_for_path`, `lsp_kind_label`, `normalize_lsp_symbols`, `infer_identifier_col` (saute les mots-clés de déclaration quand `column <= 1`) et retry à froid (`started_at < 6s`) sur `references`.
    - `src/server/mod.rs` : endpoints `GET /api/ide/atlas/file` et `POST /api/ide/atlas/refs`.
  - **Outil agent (`atlas_query`)** :
    - `src/tools/mod.rs` & `src/engine/react.rs` : outil read-only exposé dans les modes `Normal`, `Architecture`, `Constrained` et `SubAgentRunner`, supportant `file`, `hover`, `definition`, `references` (avec lecture prioritaire sur `.ide/shadows/...` en Mode 2).
  - **Frontend (`earnest-ide/ui`)** :
    - `js/features/atlas-panel.js` (`createAtlasPanel`), câblé dans `index.html` (`#act-btn-atlas`, `#view-atlas`) et `js/app.js`.
- **Packaging** :
  - `cargo build --manifest-path earnest-ide\src-tauri\Cargo.toml --release` OK (`31.09s`).
  - `D:\Projet\Hernest\dist\Earnest-Suite-Setup.zip` et `D:\Projet\Hernest\dist\Earnest-Suite-Setup` à jour.

## Décisions prises
- Réutilisation directe de `LspManager` dans `earnest-ide/core` plutôt qu'une dépendance locale vers `D:\Projet\earnest-atlas` afin de préserver la portabilité CI GitHub Actions.
- Les correctifs effectués dans `D:\Projet\earnest-atlas` (`src/lsp/client.rs`, `src/index/symbols.rs`, `src/cli.rs`, `tests/mock_lsp.rs`) restent dans le dépôt séparé `D:\Projet\earnest-atlas`.

## Derniers résultats de tests vérifiés
- `node --input-type=module --check` sur `earnest-ide\ui\js\app.js` : exit `0` (correctif anti-freeze streaming tokens + arborescence).
- `node --check earnest-ide\ui\js\features\atlas-panel.js` & `app.js` : exit `0`.
- `cargo test --manifest-path earnest-ide\core\Cargo.toml infer_identifier_col_skips_declaration_keywords` : `1 passed; 0 failed`.
- `cargo test --manifest-path earnest-ide\core\Cargo.toml atlas_query_schema_and_explicit_errors` : `1 passed; 0 failed`.
- `cargo test --manifest-path earnest-ide\core\Cargo.toml --test governance_tests --test json_repair_robustness` : `6 passed` + `4 passed`.
- **Validation terrain (`earnest-ide` sur `D:\Projet\earnest-atlas`)** :
  - `run_770f3cfe5cfd` (`GET /api/stats`) : `atlas_query(file)` utilisé, `cargo test` (6/6) et `cargo clippy --all-targets -- -D warnings` verts.
  - `atlas_query(references)` validé sur `IndexStore` (21 références) et `search` (5 références).
- **Note connue (hors scope)** : en suite complète parallèle/séquentielle de `earnest-ide-core`, `db::connection::tests::prune_old_conversations_deletes_over_90_days` échoue par interaction d'état (`LAST_PRUNE_EPOCH_SECS`) mais passe isolément (`1 passed; 0 failed`).

## Roadmap prioritaire
- **[P0] Auto-mise à jour au démarrage (`earnest-ide-desktop` & `earnest-desktop`)** :
  - Vérification non bloquante au lancement (GitHub Releases `latest.json` ou partage `P:\Documents\EARNEST_SUITE\version.json`) comparée à `env!("CARGO_PKG_VERSION")`.
  - Si une version plus récente existe : bannière/notification non intrusive dans l'UI avec bouton **« Mettre à jour »** (téléchargement de l'installeur + lancement silencieux `/SILENT` / `/CLOSEAPPLICATIONS` et redémarrage).

## Stabilisation 2026-12-21 → 2026-12-26 (validé en production)
- **Root cause anciens contextes Mode 3 (`dd24320`, `eee2a55`)** : suppression de l'injection `LIMIT 12` d'anciens runs depuis `data.db` en Mode 3 Architecture (et filtrage `created_at >= feature_reset_at:<workspace>` + `LIMIT 3` hors Mode 3) ; bouton `🆕 Feature` supprime `.ide/`, pose `feature_reset_at`, saute `restoreRecentChatHistory()`, recharge la page et ouvre la modale de choix de mode (`POST /api/ide/governance/set_mode`).
- **Bascule & OpenAI-compatible custom (`8b92b67`, `8a4684e`, `1e5fbc7`, `603d40c`)** : support `reasoning_effort` (`low|medium|high|xhigh`) sur endpoints OpenAI-compatible custom (`muse-inference` / `glimmer_1_5`), fix double `/v1/v1` dans `ping()` / `chat_openai()`, suppression de l'override `arch` sur le modèle choisi en Mode 1 sans délégation active, barre de chat simplifiée (`Dual`, sélecteur élargi, `Xhigh`).
- **Économie de tokens Mode 3 (`7e9fde2`)** : `read_file` plafonné à 150 lignes max en Mode 3 Architecture.
- **Anti-contournement (`0fd7acf`)** : règle anti-reward-hacking ajoutée au prompt Mode 3 Architecte.
- **Qualité & outillage (`e258c54`, `4a960e7`, `a3a9d70`, `74c101e`, `a4c80a8`, `4376fd2`, `8044235`, `10d4329`)** : persistance `prompt_tokens`/`completion_tokens`, durées `Xh Ym Zs`, MCP externes (`mcp_list_tools`/`mcp_call_tool`), `earnest-doctor` (`🩺 Doctor`), `earnest-deliveries audit` dans l'installeur, vue SQL `v_runs_with_projects`, `kb.db` persistante dans `%USERPROFILE%\.local\share\agent-manager\kb.db`, fix test flaky `LAST_PRUNE_EPOCH_SECS` (**117/117** tests Rust verts), tests E2E Playwright UI (**3/3** verts), décodage pièces jointes Cockpit `/api/run/stream`.
