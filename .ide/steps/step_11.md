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

