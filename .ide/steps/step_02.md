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

