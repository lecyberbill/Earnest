## Étape 11 — `react.rs` : test C8 `pdf_merge_and_split_dispatch_and_paranoid_block`

Dans `mod tests`, juste après `create_pdf_and_create_svg_dispatch_and_paranoid_block` (l.2069), ajouter un helper local :
```rust
fn synth_pdf(pages: usize, marker: &str) -> Vec<u8>
```
Même recette qu'à l'Étape 6 (ids `1=Catalog`, `2=Pages`, pages `1+2*i`, flux non compressé `BT /F1 12 Tf 72 700 Td ({marker} {i}) Tj ET`, xref + trailer exacts).

Test :
1. Créer `conn` in-memory, `router`, `tmp` (`std::env::temp_dir().join(format!("earnest_pdf_ops_{}", std::process::id()))`, `remove_dir_all` puis `create_dir_all`).
2. `engine` avec les **10 champs** identiques à l.2018-2029 (`output_dir: Some(tmp.display().to_string())`, `paranoid_mode: false`).
3. Écrire `tmp/a.pdf` et `tmp/b.pdf` = `synth_pdf(2, "A")` / `synth_pdf(2, "B")`.
4. `dispatch_tool("pdf_merge", {"inputs":[a,b],"output":"merged.pdf"}, "run_test")` → `status == "ok"` ; relire `tmp/merged.pdf` → contient `"/Count 4"`.
5. `dispatch_tool("pdf_split", {"path":"merged.pdf","pages":"2,1","output":"split.pdf"}, "run_test")` → `status == "ok"` ; `split.pdf` contient `"/Count 2"`.
6. `dispatch_tool("pdf_merge", {"inputs":["inexistant.pdf"],"output":"x.pdf"}, ...)` → `status == "error"`, aucune panique.
7. `let paranoid = ReActEngine { paranoid_mode: true, ..engine };` → les deux outils renvoient `status == "blocked"`.
8. Nettoyer le dossier temp.

