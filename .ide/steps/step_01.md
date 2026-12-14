## Architecture — `pdf_rotate` (90/180/270) natif, zéro dépendance, zéro unsafe

### État réel du dépôt (vérifié par grep, aucune hypothèse)
- `crates/earnest-pdf/src/manip.rs` : **1161 lignes**. Présents : `build` (l.622), `build_with_crop` (l.630), `parse_page_spec` (l.740), `split_pdf` (l.788), `crop_pdf` (l.799, appelle `build_with_crop(..., Some((box_pts, subset.as_ref())), output)` l.826), `serialize`, `write_pdf` (l.611), `Graft`, `Doc`, `Obj`, `PageRef`, `document_pages`, `dict_value_raw`, `match_ref`, `parse_doc`. **`rotate_pdf` ABSENT** → C1 échoue en l'état.
- `crates/earnest-pdf/src/lib.rs` : l.1 `#![forbid(unsafe_code)]` ; l.34 `pub use manip::{crop_pdf, merge_pdfs, split_pdf};` → **à étendre** avec `rotate_pdf`.
- `crates/earnest-pdf/Cargo.toml` : `[dependencies]` **vide** → aucune dépendance à ajouter (contrainte « zéro dépendance » satisfaite par construction).
- `earnest-core/src/engine/react.rs` : garde paranoid **l.203-205** (`| "pdf_merge" | "pdf_split" | "pdf_crop"`) ; arms dispatch **l.659** (`pdf_merge`), **l.685** (`pdf_split`), **l.704-730** (`pdf_crop`, suivi de `"read_image"`) ; liste mutative **l.1342** ; liste `record_file` **l.1346** ; test `pdf_merge_split_crop_dispatch_and_paranoid_block` **l.2147**, boucle paranoid **l.2241** `for tool in ["pdf_merge", "pdf_split", "pdf_crop"]`.
- `earnest-core/src/tools/mod.rs` : schémas `pdf_merge` **l.1148**, `pdf_split` **l.1163**, `pdf_crop` **l.1179** → point d'insertion après l.1195.
- Deux **projets Cargo indépendants** (aucun `Cargo.toml` racine) → chaque sonde `cargo_test` porte un `command` ciblé.

### Décision de conception : généraliser `build_with_crop` sans dupliquer
`build_with_crop` porte déjà `crop: Option<([f64;4], Option<&HashSet<usize>>)>` — une valeur scalaire appliquée à un **sous-ensemble** de pages. La rotation a exactement la même forme. Plutôt qu'un 5ᵉ paramètre positionnel (qui casserait les 2 appels existants), on introduit un type d'options unique :

```rust
#[derive(Default)]
struct PageOverrides<'a> {
    crop: Option<([f64; 4], Option<&'a std::collections::HashSet<usize>>)>,
    rotate: Option<(i32, Option<&'a std::collections::HashSet<usize>>)>,
}
```
Signature : `fn build_with_crop(docs: &[Doc], selection: &[(usize, usize)], overrides: PageOverrides<'_>, output: &Path) -> Result<usize, String>`.
Les 2 sites d'appel existants sont mis à jour mécaniquement :
- `build` (l.627) → `build_with_crop(docs, selection, PageOverrides::default(), output)`
- `crop_pdf` (l.826) → `build_with_crop(&[doc], &selection, PageOverrides { crop: Some((box_pts, subset.as_ref())), ..Default::default() }, output)`

Dans la boucle de graft, **après** le bloc `/CropBox` (l.679-682) et **avant** `/Resources` (l.683) :
```rust
if let Some((deg, subset)) = overrides.rotate {
    let apply = match subset { Some(set) => set.contains(page_idx), None => true };
    if apply {
        dict.extend_from_slice(format!(" /Rotate {deg}").as_bytes());
    }
}
```
→ **une seule boucle de graft**, aucune duplication, `/Rotate` posé uniquement sur les pages ciblées, toutes les pages conservées.

### Pièges neutralisés
1. **`/Rotate` entier nu** (`/Rotate 90`), jamais `[90]` ni `90.0` → `format!(" /Rotate {deg}")` avec `deg: i32`.
2. **`degrees` hors {90,180,270}** → `Err` **AVANT** tout `parse_doc` (échec rapide) : `format!("pdf_rotate: angle invalide {degrees} (valeurs acceptées : 90, 180, 270)")`.
3. **`page_spec`** : `None` **ou** `Some("all")` **ou** `Some("")` → toutes les pages (`None` subset) ; sinon `parse_page_spec(spec, pages.len())?` → `HashSet<usize>` 0-based.
4. **`earnest_core` est en `edition = "2024"`** : `gen` est un mot réservé → jamais de variable nommée `gen`.
5. **Clippy `-D warnings`** : `&Path` (jamais `&PathBuf`), `is_empty()` (jamais `len() == 0`), pas de `return` final inutile.
6. **`receipt.record_file`** (l.1346) ne lit que `path`/`file_path` → `pdf_rotate` produit `output` : le lookup doit couvrir `fn_args["output"]`, sinon la preuve de fichier produit n'est jamais enregistrée.
7. **Filtre de sonde** : toujours le **nom complet** du test (`manip::tests::rotate_pdf_sets_rotate_and_rejects_invalid_angle`), jamais un filtre tronqué (`manip::tests` seul → 0 test).

---

