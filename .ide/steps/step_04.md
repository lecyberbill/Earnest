## Étape 3 — `manip.rs` : greffe + renumérotation déterministe + sérialisation

```rust
struct Graft { next_id: u32, map: HashMap<(usize, u32), u32>, queue: Vec<(usize, u32)>, out: BTreeMap<u32, Obj> }
```
- `fn slot(&mut self, doc: usize, num: u32) -> u32` — si `(doc,num)` déjà mappé, renvoie l'id ; sinon alloue `next_id`, `next_id += 1`, empile. **Déterministe** : ordre d'appel = ordre de parcours des pages puis des dictionnaires.
- `fn rewrite(&mut self, doc: usize, raw: &[u8]) -> Vec<u8>` — parcourt `raw`, à chaque position tente `match_ref` ; si succès → écrit `format!("{} 0 R", self.slot(doc, n))` et saute ; sinon copie l'octet. N'est appelé **que sur des `dict`**, jamais sur `stream`.
- `fn drain(&mut self) -> Result<(), String>` — tant que `queue` non vide : pop `(doc, num)`, récupérer `Obj` ; `new_dict = rewrite(doc, &obj.dict)` ; si `stream` présent : **supprimer** la sous-chaîne `/Length …` du dict puis réinjecter ` /Length {n}` (n = longueur réelle du stream) ; insérer `out[slot] = Obj { dict: new_dict, stream: obj.stream.clone() }`.
- `fn serialize(&self, pages_id: u32, kids: &[u32]) -> Result<Vec<u8>, String>` — écrit : `%PDF-1.4\n`, `%\xE2\xE3\xCF\xD3\n`, puis pour chaque id **croissant** : `{id} 0 obj\n{dict}\n` + si stream `stream\n{octets}\nendstream\n` + `endobj\n`. Collecte les offsets. Puis `xref\n0 {n+1}\n0000000000 65535 f \n` + une ligne `{:010} 00000 n \n` par offset. Puis `trailer\n<< /Size {n+1} /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF\n`.
- `fn write_pdf(bytes: &[u8], output: &Path) -> Result<(), String>` — `create_dir_all(parent)` si non vide, puis `fs::write`, `Err` formaté `"pdf: écriture impossible de {} : {e}"`.
- `fn build(docs: &[Doc], selection: &[(usize, usize)], output: &Path) -> Result<usize, String>` — cœur commun :
  * ids réservés : `1 = Catalog`, `2 = Pages`, `next_id = 3`.
  * Pour chaque `(doc_idx, page_idx)` : `page_id = graft.next_id; graft.next_id += 1;` puis construire le dict page :
    ```text
    << /Type /Page /Parent 2 0 R
       {mediabox_rewritten} {resources_rewritten} {contents_rewritten} >>
    ```
    où `mediabox`/`resources` proviennent du `PageRef` (héritage déjà appliqué par l'étape 2) via `graft.rewrite(doc_idx, raw)`, et `contents` = `dict_value_raw(page_dict, b"Contents")` réécrit. Absent → `Err("pdf: page {num} sans /Contents")`.
  * `graft.out.insert(1, Obj { dict: b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), stream: None })`.
  * `graft.out.insert(2, Obj { dict: format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids_str, kids.len()), stream: None })`.
  * `graft.drain()?` puis `serialize` puis `write_pdf`.
  * **Ordre** : tous les `rewrite` des pages sont faits **avant** `drain()` (les ids des pages sont ainsi stables et croissants dans l'ordre demandé).

