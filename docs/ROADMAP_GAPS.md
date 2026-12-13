# État d'avancement & Ce qu'il reste à faire

## Récemment intégré
- **`crates/earnest-pdf`** (`#![forbid(unsafe_code)]`, zéro dépendance) + outil natif `create_pdf` dans `earnest-core` (`docs/earnest_overview.pdf`) :
  - Liens hypertextes cliquables automatiques (`/Subtype /Link` + `/URI`) pour toute URL `http://` / `https://`.
  - Table des matières automatique (`include_toc: true` via `create_pdf_with_options` et `create_pdf`).
  - Images JPEG embarquées sans dépendance (`/Filter /DCTDecode`, parseur SOF0–SOF3).
  - Remplacements propres des symboles courants hors WinAnsi (`→`, `←`, `≥`, `≤`, `≠`, `✓`, `✗`, etc.).
- **`crates/earnest-svg`** (`#![forbid(unsafe_code)]`, zéro dépendance) + outil natif `create_svg` (`bar`, `line`, `pie`, `donut`, `gauge`, `scatter`, `diagram` avec courbes de Bézier sur liens non adjacents) tolérant aux formats de petits modèles (`docs/earnest_architecture.svg`).
- **Correctif Shadow Worktree (`earnest-ide`)** : `merge_to_workspace` ignore `.ide` et `.ide/` pour éviter les erreurs `os error 5` sur les fichiers de gouvernance verrouillés.
- **Tests d'intégration** :
  - `earnest-core` : test `create_pdf_and_create_svg_dispatch_and_paranoid_block` dans `earnest-core/src/engine/react.rs`.
  - `earnest-ide` : test `merge_to_workspace_skips_ide_governance_files` dans `earnest-ide/core/tests/governance_tests.rs`.
- **UI Desktop (`ui/js/components/artifacts-view.js` + `earnest-core/src/server/mod.rs`)** :
  - Endpoint binaire `/api/artifacts/raw` + aperçu PDF natif en `<iframe>`.
  - Aperçu vectoriel SVG centré sur fond sombre et fiche dédiée pour les fichiers Office (`.docx`, `.xlsx`, `.pptx`).
- **`pdf_merge` / `pdf_split` maison (`crates/earnest-pdf/src/manip.rs`)** :
  - Zéro dépendance externe, `#![forbid(unsafe_code)]`, renumérotation `N G R` hors flux binaires, table `xref` avec gestion des trous d'ID, héritage `/Resources` & `/MediaBox`, et rejets explicites (`/Encrypt`, `/Type /ObjStm`, bornes invalides, `page_spec` vide).
  - **12/12 tests verts** (`4` unit `manip::tests`, `3` `layout`, `4` `pdf_validity`, `1` doc-test) + `cargo clippy --all-targets -- -D warnings` propre (`0` warning).
- **Outils natifs `earnest-core` ajoutés** :
  - `read_pptx`, `zip_create`, `zip_extract` (protection Zip Slip) — **C1–C7** validés en local.
  - `manage_task` (schéma JSON), `write_file`, `edit_file` multi-édition atomique (`edits: [...]`), `schedule_task` (`cron_pulse`).
  - MCP `earnest_run` : paramètre optionnel `provider_id`.
- **Fiabilisation du harnais `earnest-ide`** :
  - Shadow worktree persistant par chantier (`.ide/active_shadow`) + relais auto **`.ide/SESSION_HANDOFF.md`** (fichiers stagés + dernier `shadow_check` injectés au redémarrage).
  - `write_code(edits)` / `append` / `shadow_copy` résolus sur `effective_shadow_path(policy)` (shadow-first).
  - `shadow_check` auto-détecte le `Cargo.toml` parent des fichiers stagés (+ paramètre optionnel `manifest_path`).
  - Modale de gouvernance non bloquante (suppression du `prompt()` WebView2 bloquant, `fetchWithTimeout`, fermeture immédiate) + bouton `💭` pour afficher/masquer la réflexion.

## Pistes d'évolution futures (optionnelles)
- Décodeur PNG sans dépendance (ou intégration vectorielle directe SVG → opérateurs PDF `m`/`l`/`c`/`re`) dans `earnest-pdf`.
- Embarquement de polices TrueType/CIDFont pour Unicode complet (caractères non-latins, emoji natifs) dans `earnest-pdf`.
- **Micro-VM EARNEST Appliance (indépendante de l'OS hôte)** :
  - Empaquetage des services headless (`earnest-ide-core`, `earnest-core`, `kb` BCPE, `wf-mcp`) dans une micro-distribution Linux dédiée (Debian Slim ou NixOS reproductible) avec `git`, `rust`, `node`, `python3` et `chromium` headless.
  - Suppression de l'adhérence Windows (pipes/verrous/shell), snapshots VM instantanés avant exécution autonome, pare-feu sortant strict (whitelist Aurora + API LLM uniquement) et accès depuis l'hôte via navigateur ou client léger.
  - Adaptations mineures requises : binding `--host 0.0.0.0` avec authentification Bearer, fallback `python3` sur Linux dans `/api/ide/preview/start`, et sélection Chromium headless dans `earnest-browser`.
- **Earnest Hive — Mode Essaim / Ruche Multi-Nœuds (A2A)** :
  - Communication entre plusieurs instances EARNEST nommées sur LAN / WireGuard / Tailscale (chacune avec son nom, son rôle et son LLM local/cloud).
  - Annuaire & découverte (`GET /api/hive/card`), délégation de sous-tâches (`POST /api/hive/delegate`, suivi SSE `/api/hive/tasks/:id/stream`), messagerie asynchrone & tableau partagé (`hive_board`).
  - Délégation sous contrats : possibilité d'embarquer des invariants SHA-256 dans une délégation inter-nœuds (validation en `shadow_worktree` avant retour de branche Git).
  - Prérequis à cadrer : dépôt Git partagé pour branches par nœud (`hive/<noeud>/<task>`), garde-fou anti-boucle (`max_hops` + budget global tokens/temps) et authentification mutuelle par token.
- **Diarisation N-intervenants sur `transcribe_media`** :
  - Décision prise : ne pas utiliser `whisper.cpp --tinydiarize` (`tdrz`) pour afficher des `[Intervenant 1] / [Intervenant 2]` trompeurs (il ne détecte qu'un changement de tour de parole sans ré-identification des voix à 3+ locuteurs).
  - Cible retenue : vraie diarisation locale multi-intervenants via embeddings vocaux + clustering (ex. `sherpa-onnx` hors ligne sans Python, ou `pyannote`).
- **3e agent contrôleur (gouvernance / arbitrage)** :
  - Option facultative à exposer dans l'UI/config **uniquement lorsque `>= 3` modèles LLM** sont renseignés (non imposé par défaut).
