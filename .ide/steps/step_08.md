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

