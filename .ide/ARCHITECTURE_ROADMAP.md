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

## Étape 1 — `crates/earnest-pdf/src/manip.rs` : socle de scan + `parse_doc`

Créer le fichier. En-tête doc `//!` uniquement (PAS de `#![...]` : l'attribut crate-level est déjà dans `lib.rs`).

Imports exacts : `use std::collections::{BTreeMap, HashMap};` `use std::path::Path;` `use std::fmt::Write as _;`

Types privés :
```rust
struct Obj { dict: Vec<u8>, stream: Option<Vec<u8>> }
struct Doc { objs: BTreeMap<u32, Obj>, root: u32 }
```
(`dict` ne contient jamais le mot-clé `stream` ; `stream` ne contient jamais les octets du dictionnaire.)

Helpers privés, signatures exactes à respecter :
- `fn find_sub(hay: &[u8], needle: &[u8], from: usize) -> Option<usize>`
- `fn skip_ws(d: &[u8], mut i: usize) -> usize` — saute `\0 \t \n \x0c \r ` 
- `fn parse_uint(d: &[u8], i: usize) -> Option<(u64, usize)>`
- `fn match_ref(d: &[u8], i: usize) -> Option<(u32, u16, usize)>` — matche `N ws G ws R` et renvoie l'index **après** `R`
- `fn match_obj_header(d: &[u8], i: usize) -> Option<(u32, u16, usize)>` — matche `N ws G ws obj` et renvoie l'index après `obj`
- `fn is_delim(b: u8) -> bool` — `b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'`
- `fn scan_int_objects(d: &[u8]) -> HashMap<u32, u32>` — pré-passe : tout objet dont le corps trimé est **exclusivement** un entier suivi de `endobj` → `num -> valeur` (résout `/Length` indirect)

`fn parse_doc(path: &Path) -> Result<Doc, String>` — étapes exactes :
1. `let bytes = std::fs::read(path).map_err(|e| format!("pdf: lecture impossible de {} : {e}", path.display()))?;`
2. Si `!bytes.starts_with(b"%PDF")` → `Err(format!("pdf: {} n'est pas un fichier PDF (en-tête %PDF absent)", path.display()))`.
3. `let ints = scan_int_objects(&bytes);`
4. Boucle `i = 0` : `match_obj_header` → pour chaque objet trouvé, `parse_body(&bytes, after, &ints, num)` → insère dans `objs`. Avance `i` à la fin du corps. Si aucun header à `i`, `i += 1`.
5. `parse_body` : chercher `endobj` (absent → `Err("pdf: objet {num} non terminé (endobj manquant)")`) ; chercher `stream` ; si `stream < endobj` → `dict = bytes[after..stream]`, consommer `\r\n` ou `\n`, `n = /Length` direct ou via `ints`, si introuvable → `Err("pdf: /Length irrésolu pour l'objet {num}")`, `stream_bytes = bytes[start..start+n]`. Sinon `dict = bytes[after..endobj]`, `stream = None`.
6. **Rejets explicites** (contrat C4) : si un `dict` contient `/Type /ObjStm` → `Err("pdf: flux d'objets compressés (/Type /ObjStm) non supporté")` ; `/Type /XRef` → `Err("pdf: flux xref compressé (/Type /XRef) non supporté")`.
7. Trailer : `find_sub(&bytes, b"trailer", 0)` → chercher `/Root` dans les 4096 octets suivants, `match_ref` → `root`. Si `/Encrypt` présent dans la zone trailer **ou** dans n'importe quel `dict` → `Err("pdf: document chiffré (/Encrypt) non supporté")`.
8. Si pas de trailer : dernier recours = objet dont `dict` contient `/Type /Catalog`. Si aucun → `Err("pdf: catalogue /Root introuvable")`.

## Étape 2 — `manip.rs` : extraction des valeurs, arbre de pages, héritage

- `fn dict_value_raw(dict: &[u8], key: &[u8]) -> Option<Vec<u8>>` — trouve `/<key>`, saute les espaces, puis renvoie le **token brut complet** : soit `N G R` (via `match_ref`), soit un `<< … >>` équilibré, soit un `[ … ]` équilibré, soit un littéral `(...)` échappé, soit un nombre/nom. Jamais de valeur partielle.
- `fn dict_name(dict: &[u8], key: &[u8]) -> Option<Vec<u8>>` — pour lire `/Type` (`Pages`, `Page`, `Catalog`).
- `struct PageRef { num: u32, resources: Option<Vec<u8>>, mediabox: Option<Vec<u8>> }`
- `fn collect_pages(doc: &Doc, node: u32, res: Option<Vec<u8>>, mb: Option<Vec<u8>>, out: &mut Vec<PageRef>) -> Result<(), String>` :
  * `dict = doc.objs.get(&node)` sinon `Err("pdf: référence {node} non résolvable")`.
  * `res = dict_value_raw(dict, b"Resources").or(res)` ; `mb = dict_value_raw(dict, b"MediaBox").or(mb)` (l'**enfant écrase** l'hérité).
  * Si `/Type` == `Pages` → lire `/Kids` (tableau), extraire chaque `N G R` via `match_ref` en avançant, récursion dans l'ordre du tableau. Tableau absent → `Err`.
  * Si `/Type` == `Page` → `out.push(PageRef { num: node, resources: res, mediabox: mb })`.
  * Autre → `Err("pdf: nœud {node} ni /Page ni /Pages")`.
- `fn document_pages(doc: &Doc) -> Result<Vec<PageRef>, String>` : `dict_value_raw` du `/Pages` du catalogue → `collect_pages` depuis la racine avec `None, None`. 0 page → `Err("pdf: aucune page trouvée")`.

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

## Étape 5 — `manip.rs` : `pub fn split_pdf` + `parse_page_spec`

- `fn parse_page_spec(spec: &str, total: usize) -> Result<Vec<usize>, String>` :
  * `spec.trim()` vide → `Err("pdf_split: page_spec vide")`.
  * Découper sur `','` ; chaque part trimée ; vide → `Err("pdf_split: segment vide dans page_spec")`.
  * `a-b` → `parse::<usize>()`, rejeter `0`, rejeter `b < a` → `Err("pdf_split: plage invalide '{part}'")` ; pousser `a..=b`.
  * `n` → pousser `n`, rejeter `0`.
  * Résultat vide → `Err`.
  * **Étape séparée** : si un `p > total` → `Err(format!("pdf_split: page {p} hors bornes (document de {total} page(s))"))`.
- `pub fn split_pdf(input: &Path, page_spec: &str, output: &Path) -> Result<usize, String>` : `parse_doc` → `document_pages` → `parse_page_spec(spec, pages.len())` → `selection: Vec<(usize,usize)> = pages_1based.map(|p| (0usize, p - 1))` → `build(&[doc], &selection, output)?` → `Ok(selection.len())`.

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

## Étape 7 — `manip.rs` : tests C3 + C4

- **C3** `#[test] fn split_pdf_respects_requested_order()` : `synth_pdf(2, "ORD", false)` → `split_pdf(&p, "2,1", &out)` → `Ok(2)` ; fichier contient `"/Count 2"` ; `pos("ORD text 2") < pos("ORD text 1")`.
- **C4** `#[test] fn rejects_encrypted_objstm_out_of_bounds_and_empty_spec()` :
  * `/Encrypt` : `synth_pdf(1,...)` + injecter ` /Encrypt << /Filter /Standard >>` dans le trailer avant `trailer` → `merge_pdfs` → `Err` contenant `Encrypt`.
  * `/Type /ObjStm` : injecter un objet `<< /Type /ObjStm /N 1 /First 0 /Length 0 >>` → `Err` contenant `ObjStm`.
  * hors bornes : `split_pdf(&p, "5", &out)` sur 2 pages → `Err` contenant `hors bornes`.
  * spec vide : `split_pdf(&p, "   ", &out)` → `Err` ; `merge_pdfs(&[], &out)` → `Err`.

## Étape 8 — `crates/earnest-pdf/src/lib.rs` : déclaration + réexport (débloque C1–C5)

- Après la ligne 31 `mod writer;` insérer `mod manip;` (module **privé**).
- Juste après, ajouter exactement :
```rust
pub use manip::{merge_pdfs, split_pdf};
```
- **Ne pas toucher** la ligne 1 `#![forbid(unsafe_code)]` ni le `[dependencies]` de `Cargo.toml`.
- À partir de cette étape la sonde C1 s'exécute réellement : `cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib manip::tests::merge_two_multipage_pdfs_keeps_all_pages_and_markers` (PowerShell : terminer par `; $LASTEXITCODE`).

## Étape 9 — `earnest-core/src/tools/mod.rs` : schémas JSON (C6)

Insérer **après** le bloc `zip_extract` (fermeture l.1093) deux `serde_json::json!({...})` :
- `"name": "pdf_merge"`, description « Fusionne plusieurs PDF en un seul, 100 % natif (aucune dépendance externe, aucun binaire) ; refuse les PDF chiffrés (/Encrypt) et à objets compressés (/ObjStm, /XRef). », `properties`: `inputs` (`{"type":"array","items":{"type":"string"},"description":"Chemins des PDF à fusionner, dans l'ordre"}`), `output` (`{"type":"string","description":"Chemin du PDF de sortie"}`), `required: ["inputs","output"]`.
- `"name": "pdf_split"`, description « Extrait une sélection de pages d'un PDF (page_spec 1-based, ex « 1-2,4 »), 100 % natif ; refuse les PDF chiffrés ou à objets compressés. », `properties`: `path`, `pages` (`{"type":"string","description":"Sélection 1-based, ex: 1-3,5"}`), `output`, `required: ["path","pages","output"]`.

## Étape 10 — `earnest-core/src/engine/react.rs` : câblage (C7)

1. **Garde paranoid** (après l.201 `| "zip_extract"`) : ajouter `| "pdf_merge"` et `| "pdf_split"`.
2. **Arms de dispatch** après la fermeture de `"zip_extract"` (l.655, avant `"read_image"`) :
```rust
"pdf_merge" => {
    let out_raw = args["output"].as_str().unwrap_or("merged.pdf");
    let out_path = {
        let base = Self::resolve_output_dir(self.output_dir.as_deref());
        let p = std::path::Path::new(out_raw);
        if p.is_absolute() { p.to_path_buf() } else { base.join(p) }
    };
    let mut owned: Vec<String> = args["inputs"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let base = Self::resolve_output_dir(self.output_dir.as_deref());
    for s in &mut owned {
        let p = std::path::Path::new(s.as_str());
        if !p.is_absolute() { *s = base.join(p).display().to_string(); }
    }
    let refs: Vec<&std::path::Path> = owned.iter().map(std::path::Path::new).collect();
    match earnest_pdf::merge_pdfs(&refs, &out_path) {
        Ok(pages) => serde_json::json!({"status":"ok","path": out_path.display().to_string(),"pages": pages}).to_string(),
        Err(e) => serde_json::json!({"status":"error","error": e}).to_string(),
    }
}
"pdf_split" => {
    let raw = args["path"].as_str().unwrap_or("");
    let pages = args["pages"].as_str().unwrap_or("");
    let out_raw = args["output"].as_str().unwrap_or("split.pdf");
    let resolve = |s: &str| -> std::path::PathBuf {
        let base = Self::resolve_output_dir(self.output_dir.as_deref());
        let p = std::path::Path::new(s);
        if p.is_absolute() { p.to_path_buf() } else { base.join(p) }
    };
    let in_path = resolve(raw);
    let out_path = resolve(out_raw);
    match earnest_pdf::split_pdf(&in_path, pages, &out_path) {
        Ok(n) => serde_json::json!({"status":"ok","path": out_path.display().to_string(),"pages": n}).to_string(),
        Err(e) => serde_json::json!({"status":"error","error": e}).to_string(),
    }
}
```
3. **Liste mutative** l.1267 : ajouter `"pdf_merge" | "pdf_split"` dans le `matches!`.
4. **`record_file`** l.1270 : remplacer le lookup par
   `if let Some(p) = fn_args["path"].as_str().or_else(|| fn_args["file_path"].as_str()).or_else(|| fn_args["output"].as_str())`
   et ajouter `"pdf_merge" | "pdf_split"` au `matches!` interne l.1271 (sinon aucun fichier produit n'est comptabilisé).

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

## Étape 12 — Validation finale (PowerShell 5.1 : `;`, jamais `&&`)

```powershell
cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib; $LASTEXITCODE
cargo test --manifest-path crates/earnest-pdf/Cargo.toml; $LASTEXITCODE
cargo clippy --manifest-path crates/earnest-pdf/Cargo.toml --all-targets -- -D warnings; $LASTEXITCODE
cargo test --manifest-path earnest-core/Cargo.toml --lib engine::react::tests::pdf_merge_and_split_dispatch_and_paranoid_block; $LASTEXITCODE
cargo test --manifest-path earnest-core/Cargo.toml --lib; $LASTEXITCODE
```
Interdits : `cargo test` à la racine (aucun `Cargo.toml` racine) ; filtre tronqué (`manip::tests` seul ⇒ 0 test) ; `&&` / `||` sous PowerShell 5.1.

**Consigne Worker** : toutes les écritures des Étapes 1 à 11 doivent utilisent `stage_only: true` (C1–C4 et C8 ne peuvent passer qu'une fois `mod manip;` + réexport en place à l'Étape 8). Ne lever `stage_only` qu'à l'Étape 12.

---

### Note d'exécution
`Manip.rs` est absent : aucune des sondes C1–C4 ni C8 ne peut passer aujourd'hui. Le socle C5/C6/C7 (`lib.rs`, `tools/mod.rs`, `react.rs`) est également à créer intégralement. Les étapes ci-dessus sont ordonnées pour que le Worker local n'ait aucune décision à prendre : chaque section est un fichier/fonction, avec signatures, algorithmes et commandes de test exactes.