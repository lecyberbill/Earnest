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
