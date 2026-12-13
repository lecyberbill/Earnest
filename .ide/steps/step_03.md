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

