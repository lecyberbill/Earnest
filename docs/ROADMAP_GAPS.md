# État d'avancement & Ce qu'il reste à faire

## Récemment intégré
- **`crates/earnest-pdf`** (`#![forbid(unsafe_code)]`, zéro dépendance) + outil natif `create_pdf` dans `earnest-core` (`docs/earnest_overview.pdf`).
- **`crates/earnest-svg`** (`#![forbid(unsafe_code)]`, zéro dépendance) + outil natif `create_svg` (`bar`, `line`, `pie`, `donut`, `gauge`, `scatter`, `diagram` avec courbes de Bézier sur liens non adjacents) tolérant aux formats de petits modèles (`docs/earnest_architecture.svg`).
- **Correctif Shadow Worktree (`earnest-ide`)** : `merge_to_workspace` ignore `.ide` et `.ide/` pour éviter les erreurs `os error 5` sur les fichiers de gouvernance verrouillés.
- **Tests d'intégration** :
  - `earnest-core` : test `create_pdf_and_create_svg_dispatch_and_paranoid_block` dans `earnest-core/src/engine/react.rs`.
  - `earnest-ide` : test `merge_to_workspace_skips_ide_governance_files` dans `earnest-ide/core/tests/governance_tests.rs`.
- **UI Desktop (`ui/js/components/artifacts-view.js`)** : aperçu vectoriel SVG centré sur fond sombre et fiche dédiée pour les fichiers binaires (`.pdf`, `.docx`, `.xlsx`, `.pptx`) au lieu d'un dump brut.

## Ce qui manque / Prochaines étapes

### 1. Enrichissement `earnest-pdf`
- Support d'images embarquées (PNG / JPEG / logo d'en-tête).
- Support Unicode étendu (au-delà de `WinAnsiEncoding`, ex. flèches, symboles mathématiques, caractères non-latin).
- Liens hypertextes cliquables et table des matières automatique.
- Intégration directe d'un SVG (`earnest-svg`) dans une page PDF.

### 2. Aperçu PDF natif dans `ui/`
- Ajouter un endpoint binaire `/api/artifacts/raw` dans `earnest-core/src/server/mod.rs` si l'on souhaite afficher les `.pdf` directement en `<iframe>` dans l'UI desktop sans passer par « Enregistrer sous... ».
