## Étape 8 — `crates/earnest-pdf/src/lib.rs` : déclaration + réexport (débloque C1–C5)

- Après la ligne 31 `mod writer;` insérer `mod manip;` (module **privé**).
- Juste après, ajouter exactement :
```rust
pub use manip::{merge_pdfs, split_pdf};
```
- **Ne pas toucher** la ligne 1 `#![forbid(unsafe_code)]` ni le `[dependencies]` de `Cargo.toml`.
- À partir de cette étape la sonde C1 s'exécute réellement : `cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib manip::tests::merge_two_multipage_pdfs_keeps_all_pages_and_markers` (PowerShell : terminer par `; $LASTEXITCODE`).

