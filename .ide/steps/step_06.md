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

