## Étape 6 — `manip.rs` : tests C1 + C2 (`mod tests`)

Helper de fixture (dans `mod tests`, `use super::*;`) :
```rust
fn synth_pdf(pages: usize, marker: &str, inherit: bool) -> Vec<u8>
```
PDF minimal valide produit **en dur** : ids `1=Catalog`, `2=Pages`, puis pour i in 1..=pages : `page_id = 1 + 2*i`, `content_id = 2 + 2*i`. Si `inherit` : le dict `/Pages` porte `/MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >>` et chaque `/Page` n'a NI `/MediaBox` NI `/Resources`. Sinon chaque `/Page` les porte. Content stream non compressé : `BT /F1 12 Tf 72 700 Td ({marker} text {i}) Tj ET`. Terminer par une table `xref` correcte + `trailer << /Size N /Root 1 0 R >>` + `startxref` + `%%EOF`.

- **C1** `#[test] fn merge_two_multipage_pdfs_keeps_all_pages_and_markers()` :
  * `a = synth_pdf(2, "DOCA", false)`, écrire temp `a.pdf` ; `b` = `earnest_pdf::create_pdf` avec un `PdfSpec { title: "DOCBRAVO", sections remplis }`, relire son `/Count` sur disque (`pb`, ≥1).
  * `merge_pdfs(&[a_path, b_path], out)` → `Ok(total)` avec `total == 2 + pb`.
  * Lire `out` : compter les occurrences de `b"/Type /Page "` → `== total` ; `contains("/Count {total}")`.
  * `pos("DOCA text 1") < pos("DOCBRAVO") < pos("DOCA text 2")` **faux** — assertion correcte : `pos("DOCA text 1") < pos("DOCA text 2")` et `pos("DOCA text 2") < pos("DOCBRAVO")` (ordre document A complet avant B).
  * Vérifier la table `xref` : pour chaque entrée `n`, l'offset pointe exactement sur `format!("{n} 0 obj")`.
- **C2** `#[test] fn merge_preserves_inherited_resources_and_mediabox()` :
  * `merged` de `synth_pdf(2, "INH", true)` seul → chaque dict `/Page` fusionné contient `"/MediaBox"` et `"/Resources"` dans le **même objet** que `/Type /Page` (parcourir les objets sérialisés, pas un `contains` global).
  * Vérifier que l'octet-stream `BT /F1 12 Tf ... INH text 1 ... ET` est présent **à l'identique** (aucune réécriture dans le flux).
  * `synth_pdf` altéré pour pointer `/Contents 99 0 R` (99 inexistant) → `merge_pdfs` renvoie `Err` non vide.

