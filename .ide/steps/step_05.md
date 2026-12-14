## Étape 4 — `crates/earnest-pdf/src/lib.rs` : réexport

Fichier : `crates/earnest-pdf/src/lib.rs` (modification, `stage_only: true`).
Ligne 34 : remplacer
`pub use manip::{crop_pdf, merge_pdfs, split_pdf};`
par
`pub use manip::{crop_pdf, merge_pdfs, rotate_pdf, split_pdf};`

**Vérification (sonde C2)** : `cargo build --manifest-path crates/earnest-pdf/Cargo.toml` (0 erreur, `#![forbid(unsafe_code)]` intact l.1).

---

