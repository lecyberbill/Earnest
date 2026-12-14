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

