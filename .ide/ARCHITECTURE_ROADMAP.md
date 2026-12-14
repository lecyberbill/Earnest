## Architecture — `pdf_rotate` (90/180/270) natif, zéro dépendance, zéro unsafe

### État réel du dépôt (vérifié par grep, aucune hypothèse)
- `crates/earnest-pdf/src/manip.rs` : **1161 lignes**. Présents : `build` (l.622), `build_with_crop` (l.630), `parse_page_spec` (l.740), `split_pdf` (l.788), `crop_pdf` (l.799, appelle `build_with_crop(..., Some((box_pts, subset.as_ref())), output)` l.826), `serialize`, `write_pdf` (l.611), `Graft`, `Doc`, `Obj`, `PageRef`, `document_pages`, `dict_value_raw`, `match_ref`, `parse_doc`. **`rotate_pdf` ABSENT** → C1 échoue en l'état.
- `crates/earnest-pdf/src/lib.rs` : l.1 `#![forbid(unsafe_code)]` ; l.34 `pub use manip::{crop_pdf, merge_pdfs, split_pdf};` → **à étendre** avec `rotate_pdf`.
- `crates/earnest-pdf/Cargo.toml` : `[dependencies]` **vide** → aucune dépendance à ajouter (contrainte « zéro dépendance » satisfaite par construction).
- `earnest-core/src/engine/react.rs` : garde paranoid **l.203-205** (`| "pdf_merge" | "pdf_split" | "pdf_crop"`) ; arms dispatch **l.659** (`pdf_merge`), **l.685** (`pdf_split`), **l.704-730** (`pdf_crop`, suivi de `"read_image"`) ; liste mutative **l.1342** ; liste `record_file` **l.1346** ; test `pdf_merge_split_crop_dispatch_and_paranoid_block` **l.2147**, boucle paranoid **l.2241** `for tool in ["pdf_merge", "pdf_split", "pdf_crop"]`.
- `earnest-core/src/tools/mod.rs` : schémas `pdf_merge` **l.1148**, `pdf_split` **l.1163**, `pdf_crop` **l.1179** → point d'insertion après l.1195.
- Deux **projets Cargo indépendants** (aucun `Cargo.toml` racine) → chaque sonde `cargo_test` porte un `command` ciblé.

### Décision de conception : généraliser `build_with_crop` sans dupliquer
`build_with_crop` porte déjà `crop: Option<([f64;4], Option<&HashSet<usize>>)>` — une valeur scalaire appliquée à un **sous-ensemble** de pages. La rotation a exactement la même forme. Plutôt qu'un 5ᵉ paramètre positionnel (qui casserait les 2 appels existants), on introduit un type d'options unique :

```rust
#[derive(Default)]
struct PageOverrides<'a> {
    crop: Option<([f64; 4], Option<&'a std::collections::HashSet<usize>>)>,
    rotate: Option<(i32, Option<&'a std::collections::HashSet<usize>>)>,
}
```
Signature : `fn build_with_crop(docs: &[Doc], selection: &[(usize, usize)], overrides: PageOverrides<'_>, output: &Path) -> Result<usize, String>`.
Les 2 sites d'appel existants sont mis à jour mécaniquement :
- `build` (l.627) → `build_with_crop(docs, selection, PageOverrides::default(), output)`
- `crop_pdf` (l.826) → `build_with_crop(&[doc], &selection, PageOverrides { crop: Some((box_pts, subset.as_ref())), ..Default::default() }, output)`

Dans la boucle de graft, **après** le bloc `/CropBox` (l.679-682) et **avant** `/Resources` (l.683) :
```rust
if let Some((deg, subset)) = overrides.rotate {
    let apply = match subset { Some(set) => set.contains(page_idx), None => true };
    if apply {
        dict.extend_from_slice(format!(" /Rotate {deg}").as_bytes());
    }
}
```
→ **une seule boucle de graft**, aucune duplication, `/Rotate` posé uniquement sur les pages ciblées, toutes les pages conservées.

### Pièges neutralisés
1. **`/Rotate` entier nu** (`/Rotate 90`), jamais `[90]` ni `90.0` → `format!(" /Rotate {deg}")` avec `deg: i32`.
2. **`degrees` hors {90,180,270}** → `Err` **AVANT** tout `parse_doc` (échec rapide) : `format!("pdf_rotate: angle invalide {degrees} (valeurs acceptées : 90, 180, 270)")`.
3. **`page_spec`** : `None` **ou** `Some("all")` **ou** `Some("")` → toutes les pages (`None` subset) ; sinon `parse_page_spec(spec, pages.len())?` → `HashSet<usize>` 0-based.
4. **`earnest_core` est en `edition = "2024"`** : `gen` est un mot réservé → jamais de variable nommée `gen`.
5. **Clippy `-D warnings`** : `&Path` (jamais `&PathBuf`), `is_empty()` (jamais `len() == 0`), pas de `return` final inutile.
6. **`receipt.record_file`** (l.1346) ne lit que `path`/`file_path` → `pdf_rotate` produit `output` : le lookup doit couvrir `fn_args["output"]`, sinon la preuve de fichier produit n'est jamais enregistrée.
7. **Filtre de sonde** : toujours le **nom complet** du test (`manip::tests::rotate_pdf_sets_rotate_and_rejects_invalid_angle`), jamais un filtre tronqué (`manip::tests` seul → 0 test).

---

## Étape 1 — `crates/earnest-pdf/src/manip.rs` : type `PageOverrides` + généralisation de `build_with_crop`

Fichier : `crates/earnest-pdf/src/manip.rs` (modification, `stage_only: true`).

1. **Avant** `fn build` (l.622), insérer :
```rust
#[derive(Default)]
struct PageOverrides<'a> {
    crop: Option<([f64; 4], Option<&'a std::collections::HashSet<usize>>)>,
    rotate: Option<(i32, Option<&'a std::collections::HashSet<usize>>)>,
}
```
2. Remplacer la signature l.630-635 par :
```rust
fn build_with_crop(
    docs: &[Doc],
    selection: &[(usize, usize)],
    overrides: PageOverrides<'_>,
    output: &Path,
) -> Result<usize, String> {
```
3. Dans le corps, remplacer `crop.and_then(...)` (l.659) par `overrides.crop.and_then(...)` (le reste du bloc inchangé).
4. Après le bloc `/CropBox` (l.679-682), insérer le bloc `/Rotate` (voir ci-dessus).
5. Mettre à jour `build` (l.627) : `build_with_crop(docs, selection, PageOverrides::default(), output)`.
6. Mettre à jour `crop_pdf` (l.826) : `build_with_crop(&[doc], &selection, PageOverrides { crop: Some((box_pts, subset.as_ref())), ..Default::default() }, output)`.

**Vérification** : `cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib manip::tests::crop_pdf_sets_mediabox_and_cropbox_and_rejects_invalid_box` doit rester vert (non-régression de la généralisation).

---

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

## Étape 3 — `crates/earnest-pdf/src/manip.rs` : test `rotate_pdf_sets_rotate_and_rejects_invalid_angle`

Fichier : `crates/earnest-pdf/src/manip.rs`, dans `mod tests` (après `crop_pdf_sets_mediabox_and_cropbox_and_rejects_invalid_box`, l.1145+). `stage_only: true`.

Utiliser les helpers existants `synth_pdf(pages, marker, inherit, broken_contents)`, `tmp_path`, `count_pages_of`, `count_occurrences`.

```rust
#[test]
fn rotate_pdf_sets_rotate_and_rejects_invalid_angle() {
    let src = tmp_path("rot_src.pdf");
    let out = tmp_path("rot_out.pdf");
    std::fs::write(&src, synth_pdf(3, "ROTMARK", true, false)).unwrap();

    // (a) rotation ciblée sur la page 2 uniquement
    let n = rotate_pdf(&src, 90, Some("2"), &out).expect("rotate ok");
    assert_eq!(n, 3, "toutes les pages doivent être conservées");
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(count_pages_of(&bytes), 3);
    assert_eq!(count_occurrences(&bytes, b"/Rotate 90"), 1, "une seule page ciblée");
    assert!(count_occurrences(&bytes, b"ROTMARK") >= 3, "contenus préservés");

    // (b) toutes les pages via "all"
    let out_all = tmp_path("rot_all.pdf");
    rotate_pdf(&src, 180, Some("all"), &out_all).expect("rotate all ok");
    let all = std::fs::read(&out_all).unwrap();
    assert_eq!(count_occurrences(&all, b"/Rotate 180"), 3);

    // (c) None = toutes les pages
    let out_none = tmp_path("rot_none.pdf");
    rotate_pdf(&src, 270, None, &out_none).expect("rotate none ok");
    let none = std::fs::read(&out_none).unwrap();
    assert_eq!(count_occurrences(&none, b"/Rotate 270"), 3);

    // (d) angle invalide rejeté explicitement
    let err = rotate_pdf(&src, 45, None, &out).unwrap_err();
    assert!(err.contains("angle invalide"), "message attendu, obtenu: {err}");

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&out_all);
    let _ = std::fs::remove_file(&out_none);
}
```

**Vérification (sonde C1)** :
`cargo test --manifest-path crates/earnest-pdf/Cargo.toml --lib manip::tests::rotate_pdf_sets_rotate_and_rejects_invalid_angle`

---

## Étape 4 — `crates/earnest-pdf/src/lib.rs` : réexport

Fichier : `crates/earnest-pdf/src/lib.rs` (modification, `stage_only: true`).
Ligne 34 : remplacer
`pub use manip::{crop_pdf, merge_pdfs, split_pdf};`
par
`pub use manip::{crop_pdf, merge_pdfs, rotate_pdf, split_pdf};`

**Vérification (sonde C2)** : `cargo build --manifest-path crates/earnest-pdf/Cargo.toml` (0 erreur, `#![forbid(unsafe_code)]` intact l.1).

---

## Étape 5 — `earnest-core/src/tools/mod.rs` : schéma JSON `pdf_rotate`

Fichier : `earnest-core/src/tools/mod.rs` (modification, `stage_only: true`). Insérer **après** le schéma `pdf_crop` (fin l.1195), dans le même tableau/vecteur de schémas.

```rust
serde_json::json!({
    "name": "pdf_rotate",
    "description": "Fait pivoter des pages d'un PDF de 90, 180 ou 270 degrés. Toutes les pages sont conservées ; seules les pages ciblées reçoivent /Rotate.",
    "parameters": {
        "type": "object",
        "properties": {
            "input": { "type": "string", "description": "Chemin du PDF source" },
            "degrees": { "type": "integer", "enum": [90, 180, 270], "description": "Angle de rotation" },
            "page_spec": { "type": "string", "description": "Pages 1-based, ex '1-2,4' ou 'all' (défaut: toutes)" },
            "output": { "type": "string", "description": "Chemin du PDF de sortie" }
        },
        "required": ["input", "degrees", "output"]
    }
}),
```

**Vérification (sonde C4)** : présence littérale de `"name": "pdf_rotate"`.

---

## Étape 6 — `earnest-core/src/engine/react.rs` : garde paranoid + arm + listes

Fichier : `earnest-core/src/engine/react.rs` (modification, `stage_only: true`). Quatre insertions :

1. **Garde paranoid** (l.205) : après `| "pdf_crop"`, ajouter `| "pdf_rotate"`.
2. **Arm de dispatch** : après la fermeture de l'arm `"pdf_crop"` (l.730, avant `"read_image"` l.731), insérer :
```rust
"pdf_rotate" => {
    let input = fn_args
        .get("input")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "pdf_rotate: paramètre 'input' requis.".to_string())?;
    let output = fn_args
        .get("output")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "pdf_rotate: paramètre 'output' requis.".to_string())?;
    let degrees = fn_args
        .get("degrees")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| "pdf_rotate: paramètre 'degrees' (entier) requis.".to_string())?;
    let degrees = i32::try_from(degrees)
        .map_err(|_| format!("pdf_rotate: angle invalide {degrees} (valeurs acceptées : 90, 180, 270)"))?;
    let page_spec = fn_args.get("page_spec").and_then(|v| v.as_str());
    let in_path = guard_path(input, true)?;
    let out_path = guard_path(output, false)?;
    let n = earnest_pdf::rotate_pdf(in_path, degrees, page_spec, out_path)
        .map_err(|e| format!("pdf_rotate: {e}"))?;
    format!("PDF pivoté : {n} page(s) conservée(s), rotation {degrees}° appliquée.")
}
```
3. **Liste mutative** (l.1342) : ajouter `| "pdf_rotate"` après `| "pdf_crop"`.
4. **Liste `record_file`** (l.1346) : ajouter `| "pdf_rotate"` après `| "pdf_crop"`, **et** étendre le lookup pour couvrir `output` :
```rust
let produced = fn_args
    .get("path")
    .or_else(|| fn_args.get("file_path"))
    .or_else(|| fn_args.get("output"))
    .and_then(|v| v.as_str());
```

**Vérification** : `cargo build --manifest-path earnest-core/Cargo.toml` (0 erreur).

---

## Étape 7 — `earnest-core/src/engine/react.rs` : test de non-régression

Fichier : `earnest-core/src/engine/react.rs`, dans `pdf_merge_split_crop_dispatch_and_paranoid_block` (l.2147). `stage_only: true`.

1. Après le bloc `"pdf_crop"` (l.2224-2240), ajouter un bloc `"pdf_rotate"` sur le même modèle : construire un PDF temp via `earnest_pdf::create_pdf`, appeler le dispatch avec `{"input": ..., "degrees": 90, "output": ...}`, asserter que le fichier de sortie existe et que le résultat contient `"page(s) conservée(s)"`.
2. Ligne 2241 : remplacer
`for tool in ["pdf_merge", "pdf_split", "pdf_crop"] {`
par
`for tool in ["pdf_merge", "pdf_split", "pdf_crop", "pdf_rotate"] {`

**Vérification (sonde C3)** :
`cargo test --manifest-path earnest-core/Cargo.toml --lib engine::react::tests::pdf_merge_split_crop_dispatch_and_paranoid_block`

---

## Ordre d'exécution et garde-fous
- Étapes 1→4 dans `crates/earnest-pdf` (compilables et testables indépendamment), puis 5→7 dans `earnest-core`.
- **`stage_only: true` sur toutes les étapes** jusqu'à ce que les 4 sondes soient vertes ; `src/lib.rs` (étape 4) en dernier dans le crate PDF pour ne jamais exposer un symbole inexistant.
- Aucune dépendance ajoutée, aucun `unsafe`, `#![forbid(unsafe_code)]` conservé.
- Toute sonde `cargo_test` porte un `command` ciblé avec `--manifest-path` et le nom complet du test.