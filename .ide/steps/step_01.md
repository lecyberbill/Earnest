## Architecture — Moteur de layout auto-adaptatif pour `earnest-svg` (LayersSpec)

**Objectif** : rendre `render_layers` 100 % auto-adaptatif. L'API publique (`LayersSpec`, `LayerBand`, `LayerItem`, `create_svg`) reste **strictement inchangée** et purement sémantique. Tout le calcul géométrique est encapsulé dans un nouveau module interne `src/layout.rs` (std uniquement, zéro dépendance).

**État réel vérifié** : `crates/earnest-svg/src/` = `charts.rs`, `diagram.rs`, `infographic.rs` (580 lignes), `lib.rs` (200 lignes), `xml.rs`. `layout.rs` n'existe pas. `infographic.rs` contient déjà `wrap_text` (L47-75) et `est_width` (L77-79) à remplacer.

**Calibrage `MIN_CARD_W` (point utilisateur)** : le plus long nom de crate du workspace est `earnest-subagent-bus` (20 chars). En gras à 17 px avec `RATIO_BOLD=0.60` : `20 × 17 × 0.60 + 2 = 206 px`. Avec `CARD_PAD=18` (×2 = 36 px) la largeur utile serait 210−36 = 174 px < 206 px → **faux positif C5**. **Correction : `MIN_CARD_W = 260.0`** (utile = 224 px > 206 px, marge 18 px). Vérifié : `earnest-subagent-bus` tient sur une ligne sans wrap.

**Contrats scellés** : C1 (métrique texte), C2 (flex-wrap + calibrage), C3 (anti-collision titre/badge), C4 (hauteur bottom-up + viewBox), C5 (sonde géométrique 6/5/4/4/11), C6 (zéro dep + clippy -D warnings).

---

