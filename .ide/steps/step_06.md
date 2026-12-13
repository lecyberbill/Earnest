## Étape 5 — `manip.rs` : `pub fn split_pdf` + `parse_page_spec`

- `fn parse_page_spec(spec: &str, total: usize) -> Result<Vec<usize>, String>` :
  * `spec.trim()` vide → `Err("pdf_split: page_spec vide")`.
  * Découper sur `','` ; chaque part trimée ; vide → `Err("pdf_split: segment vide dans page_spec")`.
  * `a-b` → `parse::<usize>()`, rejeter `0`, rejeter `b < a` → `Err("pdf_split: plage invalide '{part}'")` ; pousser `a..=b`.
  * `n` → pousser `n`, rejeter `0`.
  * Résultat vide → `Err`.
  * **Étape séparée** : si un `p > total` → `Err(format!("pdf_split: page {p} hors bornes (document de {total} page(s))"))`.
- `pub fn split_pdf(input: &Path, page_spec: &str, output: &Path) -> Result<usize, String>` : `parse_doc` → `document_pages` → `parse_page_spec(spec, pages.len())` → `selection: Vec<(usize,usize)> = pages_1based.map(|p| (0usize, p - 1))` → `build(&[doc], &selection, output)?` → `Ok(selection.len())`.

