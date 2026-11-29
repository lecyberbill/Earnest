# État d'avancement & Ce qu'il reste à faire

## Récemment intégré
- **`crates/earnest-pdf`** (`#![forbid(unsafe_code)]`, zéro dépendance) + outil natif `create_pdf` dans `earnest-core` (`docs/earnest_overview.pdf`).
- **`crates/earnest-svg`** (`#![forbid(unsafe_code)]`, zéro dépendance) + outil natif `create_svg` (`bar`, `line`, `pie`, `diagram`) tolérant aux formats de petits modèles (`docs/earnest_architecture.svg`).
- **Correctif Shadow Worktree (`earnest-ide`)** : `merge_to_workspace` ignore `.ide` et `.ide/` pour éviter les erreurs `os error 5` sur les fichiers de gouvernance verrouillés.

## Ce qui manque / Prochaines étapes

### 1. Tests d'intégration manquants
- **`earnest-core`** : ajouter des tests dans `earnest-core/src/engine/react.rs` couvrant `dispatch_tool("create_pdf", ...)` et `dispatch_tool("create_svg", ...)` (y compris le blocage en `paranoid_mode` et les formats tolérants `items` / `nodes` en chaînes simples).
- **`earnest-ide`** : ajouter un test dédié dans `earnest-ide/core` pour vérifier que `merge_to_workspace` ignore bien `.ide/invariants.json` et `.ide/audit.log` tout en fusionnant les fichiers sources.

### 2. Enrichissement `earnest-pdf`
- Support d'images embarquées (PNG / JPEG / logo d'en-tête).
- Support Unicode étendu (au-delà de `WinAnsiEncoding`, ex. flèches, symboles mathématiques, caractères non-latin).
- Liens hypertextes cliquables et table des matières automatique.

### 3. Enrichissement `earnest-svg`
- Routage d'arêtes par courbes de Bézier / évitement de collisions pour les diagrammes à nombreux nœuds.
- Nouveaux types simples : `scatter` (nuage de points), `donut`, `gauge` (jauge de progression).
- Export/intégration directe d'un SVG dans un PDF (`earnest-pdf`).

### 4. Expérience UI Desktop (`ui/`)
- Vérifier et enrichir l'aperçu visuel natif des `.svg` et `.pdf` directement dans la galerie d'artefacts de l'interface desktop.
