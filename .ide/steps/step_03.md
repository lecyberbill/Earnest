## Étape 2 — `crates/earnest-pdf/src/manip.rs` : `pub fn rotate_pdf`

Fichier : `crates/earnest-pdf/src/manip.rs` (modification, `stage_only: true`). Insérer **après** `crop_pdf` (fin l.~830).

```rust
/// Applique `/Rotate <degrees>` aux pages sélectionnées, conserve toutes les pages.
pub fn rotate_pdf(
    input: &Path,
    degrees: i32,
    page_spec: Option<&str>,
    output: &Path,
) -> Result<usize, String> {
    if !matches!(degrees, 90 | 180 | 270) {
        return Err(format!(
            "pdf_rotate: angle invalide {degrees} (valeurs acceptées : 90, 180, 270)"
        ));
    }
    let bytes = read_source(input)?;
    let doc = parse_doc(&bytes)?;
    let pages = document_pages(&doc)?;
    if pages.is_empty() {
        return Err("pdf_rotate: document sans page".to_string());
    }
    let subset: Option<std::collections::HashSet<usize>> = match page_spec {
        None => None,
        Some(s) if s.trim().is_empty() || s.trim().eq_ignore_ascii_case("all") => None,
        Some(s) => Some(parse_page_spec(s, pages.len())?.into_iter().collect()),
    };
    let selection: Vec<(usize, usize)> = (0..pages.len()).map(|i| (0usize, i)).collect();
    build_with_crop(
        &[doc],
        &selection,
        PageOverrides { crop: None, rotate: Some((degrees, subset.as_ref())) },
        output,
    )
}
```

**Vérification** : `cargo build --manifest-path crates/earnest-pdf/Cargo.toml` doit passer (0 erreur).

---

