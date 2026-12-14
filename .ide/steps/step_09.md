## Ordre d'exécution et garde-fous
- Étapes 1→4 dans `crates/earnest-pdf` (compilables et testables indépendamment), puis 5→7 dans `earnest-core`.
- **`stage_only: true` sur toutes les étapes** jusqu'à ce que les 4 sondes soient vertes ; `src/lib.rs` (étape 4) en dernier dans le crate PDF pour ne jamais exposer un symbole inexistant.
- Aucune dépendance ajoutée, aucun `unsafe`, `#![forbid(unsafe_code)]` conservé.
- Toute sonde `cargo_test` porte un `command` ciblé avec `--manifest-path` et le nom complet du test.
