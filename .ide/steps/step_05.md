## Étape 4 — `manip.rs` : `pub fn merge_pdfs`

```rust
pub fn merge_pdfs(inputs: &[&Path], output: &Path) -> Result<usize, String>
```
1. `if inputs.is_empty() { return Err("pdf_merge: aucun fichier d'entrée fourni".to_string()); }`
2. `let docs: Vec<Doc> = inputs.iter().map(|p| parse_doc(p)).collect::<Result<_, _>>()?;`
3. `let pages_per_doc: Vec<Vec<PageRef>> = docs.iter().map(document_pages).collect::<Result<_, _>>()?;`
4. `let selection: Vec<(usize, usize)> = ` produit cartésien en préservant l'ordre des `inputs` puis des pages.
5. `if selection.is_empty() { return Err("pdf_merge: aucune page à fusionner".to_string()); }`
6. `build(&docs, &selection, output)?;` puis `Ok(selection.len())`.

