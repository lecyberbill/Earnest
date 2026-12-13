## Étape 12 — Validation finale (PowerShell 5.1 : `;`, jamais `&&`)

```powershell
cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib; $LASTEXITCODE
cargo test --manifest-path crates/earnest-pdf/Cargo.toml; $LASTEXITCODE
cargo clippy --manifest-path crates/earnest-pdf/Cargo.toml --all-targets -- -D warnings; $LASTEXITCODE
cargo test --manifest-path earnest-core/Cargo.toml --lib engine::react::tests::pdf_merge_and_split_dispatch_and_paranoid_block; $LASTEXITCODE
cargo test --manifest-path earnest-core/Cargo.toml --lib; $LASTEXITCODE
```
Interdits : `cargo test` à la racine (aucun `Cargo.toml` racine) ; filtre tronqué (`manip::tests` seul ⇒ 0 test) ; `&&` / `||` sous PowerShell 5.1.

**Consigne Worker** : toutes les écritures des Étapes 1 à 11 doivent utilisent `stage_only: true` (C1–C4 et C8 ne peuvent passer qu'une fois `mod manip;` + réexport en place à l'Étape 8). Ne lever `stage_only` qu'à l'Étape 12.

---

### Note d'exécution
`Manip.rs` est absent : aucune des sondes C1–C4 ni C8 ne peut passer aujourd'hui. Le socle C5/C6/C7 (`lib.rs`, `tools/mod.rs`, `react.rs`) est également à créer intégralement. Les étapes ci-dessus sont ordonnées pour que le Worker local n'ait aucune décision à prendre : chaque section est un fichier/fonction, avec signatures, algorithmes et commandes de test exactes.
