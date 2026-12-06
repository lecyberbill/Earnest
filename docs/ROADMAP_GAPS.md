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
