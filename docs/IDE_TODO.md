# IDE TODO — Améliorations repérées en runs réels

- [x] **`shell-guard` (message d'alternative Windows)** : `Select-Object -First 100` (PowerShell) ajouté dans `crates/shell-guard/src/rules/interactive.rs`.
- [ ] **Cohérence DOM (`shadow.rs`)** : ignorer les fichiers JS importés dynamiquement ou détecter les IDs créés en JS (`innerHTML` / `id = ...`) pour éviter le faux-positif récurrent sur `governance-bar.js`.
- [x] **Cohérence DOM en Mode 1 (`react.rs`)** : `check_html_js_dom_coherence` appelé automatiquement après `write_file`/`edit_file` sur `.html`/`.js`.
- [x] **Chargement Experience Base (`kb-view.js`)** : `loadProducts()` et `fetch('/api/ide/kb/entries')` parallélisés via `Promise.all`.
- [x] **Figement UI à l'affichage des fichiers après reprise (`app.js`)** : `openFile(..., silent)` ne déclenche plus `switchTab`/`createModel`/`LSP` en cascade à chaque onglet restauré + timeout `8s` sur `/api/ide/file`.
- [x] **Envoi de requête dans le vide après un run / reprise (`app.js`)** : verrou `isAgentRunActive` sur `executeAgentPrompt()` pour empêcher les double-runs concurrents.
- [x] **Figement UI pendant le streaming de tokens (`app.js`)** : boucle SSE time-slicée (~12 ms), buffer de tokens borné (2 spans, 6 000 chars, flush 80 ms), auto-scroll conditionnel, containment CSS, 2e PTY `EventSource` lazy, `pollIdeLogs` limité à l'onglet Logs, URL de flux via `__EARNEST_IDE_API__`.
- [x] **Arborescence pendant un run (`app.js`)** : construction DOM sûre (noms échappés), cap 1 000 entrées/dossier, timeout de fetch 8 s + bouton Réessayer, rechargement différé pendant un run et récupération d'expansion si l'arbre est remplacé.
