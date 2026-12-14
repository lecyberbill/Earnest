## Étape 1 — `crates/earnest-pdf/src/manip.rs` : type `PageOverrides` + généralisation de `build_with_crop`

Fichier : `crates/earnest-pdf/src/manip.rs` (modification, `stage_only: true`).

1. **Avant** `fn build` (l.622), insérer :
```rust
#[derive(Default)]
struct PageOverrides<'a> {
    crop: Option<([f64; 4], Option<&'a std::collections::HashSet<usize>>)>,
    rotate: Option<(i32, Option<&'a std::collections::HashSet<usize>>)>,
}
```
2. Remplacer la signature l.630-635 par :
```rust
fn build_with_crop(
    docs: &[Doc],
    selection: &[(usize, usize)],
    overrides: PageOverrides<'_>,
    output: &Path,
) -> Result<usize, String> {
```
3. Dans le corps, remplacer `crop.and_then(...)` (l.659) par `overrides.crop.and_then(...)` (le reste du bloc inchangé).
4. Après le bloc `/CropBox` (l.679-682), insérer le bloc `/Rotate` (voir ci-dessus).
5. Mettre à jour `build` (l.627) : `build_with_crop(docs, selection, PageOverrides::default(), output)`.
6. Mettre à jour `crop_pdf` (l.826) : `build_with_crop(&[doc], &selection, PageOverrides { crop: Some((box_pts, subset.as_ref())), ..Default::default() }, output)`.

**Vérification** : `cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib manip::tests::crop_pdf_sets_mediabox_and_cropbox_and_rejects_invalid_box` doit rester vert (non-régression de la généralisation).

---

