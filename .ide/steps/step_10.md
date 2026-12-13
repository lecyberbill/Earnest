## Étape 9 — `earnest-core/src/tools/mod.rs` : schémas JSON (C6)

Insérer **après** le bloc `zip_extract` (fermeture l.1093) deux `serde_json::json!({...})` :
- `"name": "pdf_merge"`, description « Fusionne plusieurs PDF en un seul, 100 % natif (aucune dépendance externe, aucun binaire) ; refuse les PDF chiffrés (/Encrypt) et à objets compressés (/ObjStm, /XRef). », `properties`: `inputs` (`{"type":"array","items":{"type":"string"},"description":"Chemins des PDF à fusionner, dans l'ordre"}`), `output` (`{"type":"string","description":"Chemin du PDF de sortie"}`), `required: ["inputs","output"]`.
- `"name": "pdf_split"`, description « Extrait une sélection de pages d'un PDF (page_spec 1-based, ex « 1-2,4 »), 100 % natif ; refuse les PDF chiffrés ou à objets compressés. », `properties`: `path`, `pages` (`{"type":"string","description":"Sélection 1-based, ex: 1-3,5"}`), `output`, `required: ["path","pages","output"]`.

