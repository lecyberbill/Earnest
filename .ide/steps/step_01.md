## Architecture — `pdf_merge` / `pdf_split` natifs (zéro dépendance, zéro unsafe)

**État réel du dépôt (vérifié par lecture, pas d'hypothèse)**
- `crates/earnest-pdf/src/manip.rs` : **N'EXISTE PAS**. Les 4 contrats `cargo_test` C1–C4 échouent donc en l'état.
- `crates/earnest-pdf/src/lib.rs` : l.1 `#![forbid(unsafe_code)]` ; l.29-31 `mod fonts; mod layout; mod writer;` ; l.94 `pub fn create_pdf` ; l.99 `create_pdf_with_options`.
- `crates/earnest-pdf/Cargo.toml` : `[dependencies]` **vide** (l.9), `edition = "2021"`, `[lib] name = "earnest_pdf"`. → rien à ajouter (C5 satisfait par construction).
- `crates/earnest-pdf/src/writer.rs` : `render()` écrit `%PDF-1.4`, ids fixes `1=Catalog, 2=Pages, 3/4/5=Fonts, 6+=pages`, `stream` non compressé, xref à offsets exacts.
- `crates/earnest-pdf/src/layout.rs` l.524 : marqueur footer `format!("Page {} / {}", index + 1, total)` → les tableaux de test peuvent s'appuyer dessus.
- `earnest-core/Cargo.toml` l.35 : `earnest-pdf = { path = "../crates/earnest-pdf" }` **déjà déclaré** ; `edition = "2024"`.
- `earnest-core/src/tools/mod.rs` l.1-10 : 10 `pub mod` ; l.1079-1093 : schéma `zip_extract` = dernier du bloc → point d'insertion.
- `earnest-core/src/engine/react.rs` : garde paranoid l.159-207 (`"zip_extract"` l.201) ; arm `"zip_extract"` l.642-655 (suivi de `"read_image"` l.656) ; liste mutative l.1267 ; lookup `record_file` l.1270 (`fn_args["path"]` puis `["file_path"]`, inner matches l.1271) ; harnais de test `create_pdf_and_create_svg_dispatch_and_paranoid_block` l.2011 avec les 10 champs exacts du struct `ReActEngine` ; `resolve_output_dir` l.98.
- Gardes réutilisables : `tools/fs.rs` l.7 `guard_path(&str) -> Result<&Path, String>` (sans test d'existence), `tools/docs_read.rs` l.10 `guard_doc_path` (avec existence), `tools/archive.rs` l.11 `guard_path(raw, must_exist)`. Toutes privées → `manip.rs` n'en dépend pas, `react.rs` réutilise `fs::guard_path` via un helper local (aucune visibilité à élargir).
- Aucun `pdf_merge`, `pdf_split`, `pdf_ops` nulle part (grep = 0).

**Pièges neutralisés dans la roadmap**
1. Le filtre `cargo test --lib` est une **sous-chaîne du nom complet** du test (`manip::tests::xxx` est un nom valide et matche). Interdit : filtre tronqué type `manip::tests` seul (→ 0 test).
2. `stream … endstream` peut contenir `N G R` et `endobj` en binaire → le parseur sépare **physiquement** `dict` et `stream` ; la réécriture de refs ne touche QUE `dict`.
3. `/Length` indirect (`/Length 12 0 R`) casse après renumérotation → **retiré puis réinjecté en direct** (`/Length <n>`) sur tout objet porteur de flux.
4. Une page sans `/Resources` ou `/MediaBox` → héritage remonté depuis les `/Pages` ancêtres (descente récursive avec contexte).
5. `receipt.record_file` (l.1270) ne lit que `path`/`file_path` ; `pdf_merge` produit `output` → **étendre le lookup** à `fn_args["output"]`, sinon la preuve de fichier produit n'est jamais enregistrée.
6. `earnest_core` est en `edition = "2024"` : `gen` est un mot réservé → jamais de variable nommée `gen`.
7. Clippy `-D warnings` : pas de `&PathBuf` (utiliser `&Path`), pas de `return` final inutile, pas de `len() == 0` (utiliser `is_empty()`).

---

