## Étape 5 — Vérification (commandes exactes, dans l'ordre)

```bash
cargo test -p earnest-svg
cargo clippy -p earnest-svg --all-targets -- -D warnings
```

Attendu : tous les tests verts (dont `layout::tests::estimate_and_wrap_respect_max_width`, `layout::tests::longest_crate_name_fits_min_card_width`, `layers_geometry::dense_layers_matrix_has_no_overflow_no_overlap`) et clippy exit 0.

**Pièges connus** :
- `estimate_text_width` retourne `f32`, `wrap_text` prend `f32` : caster explicitement `as f32` / `as f64` aux frontières (les constantes de `infographic.rs` sont `f64`).
- Ne PAS réintroduire `est_width` ni l'ancien `wrap_text` : supprimer les deux fonctions (L47-79) sinon `clippy::dead_code` en `-D warnings`.
- `draw_card` reste utilisé par `render_timeline` et `render_kpi_grid` : ne pas le supprimer, seulement retirer ses appels dans `render_layers`.
- **`MIN_CARD_W = 260.0`** (et non 210) : calibré sur `earnest-subagent-bus` (20 chars gras 17px = 206 px) + padding 36 px + marge 18 px. Le test `longest_crate_name_fits_min_card_width` verrouille ce calibrage.
- Le test `badge_never_overlaps_title` suppose que le badge bascule sous le titre pour un titre long : vérifier que `MIN_CARD_W` (260) rend bien `title_w + badge_w + 12 > inner_w` pour le titre de test.
- `RowLayout.items` doit stocker l'index **global** de l'item dans `band.items` (offset cumulé du chunk), pas l'index local, pour retrouver `&band.items[idx]` au rendu.

**Note** : la régénération du schéma dans `Earnest_doc_rates` est hors périmètre de cette étape (dossier absent du workspace) — à traiter après validation, une fois le chemin fourni.
