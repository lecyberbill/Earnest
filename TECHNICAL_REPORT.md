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
