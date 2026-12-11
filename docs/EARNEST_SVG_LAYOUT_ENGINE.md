# `earnest-svg` — Auto-Adaptive Layout Engine

> **Statut** : livré et vérifié · **Crate** : `crates/earnest-svg` (zero-dep, `#![forbid(unsafe_code)]`, std uniquement)
> **Validation** : `cargo test --all-targets` → 10/10 · `cargo clippy --all-targets -- -D warnings` → 0 avertissement

---

## 1. Principe architectural

`earnest-svg` est piloté par de **petits modèles LLM**. Ces modèles ne doivent **jamais** calculer de
coordonnées, de largeurs, de nombres de colonnes ou de hauteurs : ce serait une source d'erreur
systématique et un gaspillage de tokens.

L'API publique est donc **purement sémantique** :

| Type public | Rôle |
|---|---|
| `LayersSpec` | `kicker`, `footer`, `layers: Vec<LayerBand>` |
| `LayerBand` | `name`, `badge`, `accent`, `items: Vec<LayerItem>` |
| `LayerItem` | `title`, `body`, `tag` |
| `create_svg(path, spec)` | écrit le fichier, retourne le nombre d'octets |

**Aucun champ géométrique n'est exposé** : ni `x`, ni `y`, ni `width`, ni `columns`, ni `height`.
Tout le calcul de layout est encapsulé en Rust déterministe dans le module privé `src/layout.rs`.

```rust
// L'appelant ne fournit QUE du sens :
let spec = SvgSpec {
    title: Some("Earnest — Architecture en couches".into()),
    theme: SvgTheme::dark(),
    content: SvgContent::Layers(LayersSpec {
        layers: vec![LayerBand {
            name: "Fondations".into(),
            badge: Some("6 crates".into()),
            accent: None,
            items: vec![/* titres + descriptions, rien d'autre */],
        }],
        ..Default::default()
    }),
    ..Default::default()
};
earnest_svg::create_svg(Path::new("docs/earnest_crates_layers.svg"), &spec)?;
```

---

## 2. Les cinq corrections internes

### 2.1 Métrique de texte interne (`src/layout.rs`)

```rust
const RATIO_REGULAR: f32 = 0.54;   // largeur moyenne / caractère, sans-serif
const RATIO_BOLD:    f32 = 0.60;
const SAFETY_MARGIN: f32 = 2.0;    // absorbe les glyphes larges (W, M, @)

fn estimate_text_width(text: &str, font_size: f32, bold: bool) -> f32
fn wrap_text(text: &str, max_width: f32, font_size: f32, bold: bool) -> Vec<String>
```

* `estimate_text_width` est **conservateur** : il surestime légèrement pour garantir l'absence de
  débordement plutôt que de risquer une troncature.
* `wrap_text` découpe **au mot près** ; un mot seul plus large que `max_width` reste seul sur sa
  ligne (jamais coupé en plein milieu), et la concaténation des lignes restitue le texte normalisé.

### 2.2 Flex-wrap automatique par bande

Le moteur part d'une largeur de canvas cible (`CANVAS_W = 1200 px`) et d'une largeur minimale de
carte interne (`MIN_CARD_W = 260 px`) pour déduire lui-même la capacité d'une rangée.

> **Calibrage critique** — `MIN_CARD_W` est dimensionné sur le plus long nom de crate du workspace,
> `earnest-subagent-bus` (20 caractères). En gras à 17 px : `20 × 17 × 0.60 + 2 = 206 px`. Avec un
> padding de carte de `2 × 18 = 36 px`, la largeur utile vaut `260 − 36 = 224 px > 206 px` : le nom
> tient sur une seule ligne, sans wrap ni faux positif dans la sonde géométrique.

Quand une bande dépasse la capacité, elle est découpée en **sous-lignes équilibrées** (répartition
`n / rows` avec distribution du reste), jamais en une rangée compressée.

Mesure réelle sur le diagramme des 30 crates :

| Bande | Items | Sous-lignes calculées |
|---|---|---|
| Fondations | 6 | 3 + 3 |
| Primitives | 5 | 3 + 2 |
| Moteurs | 4 | 2 + 2 |
| Services | 4 | 2 + 2 |
| Applications | **11** | **3 + 3 + 3 + 2** |

### 2.3 Placement anti-collision titre / badge

Le moteur compare en interne :

```
title_width + badge_width + GAP  ≤  largeur utile de la carte  ?
```

* **Oui** → le badge pilule est placé à droite du titre, sur la même ligne.
* **Non** → le badge bascule **automatiquement** sur une ligne dédiée sous le titre.

Aucune superposition n'est possible : c'est une décision conditionnelle du moteur, pas un
positionnement absolu fourni par l'appelant.

### 2.4 Calcul de hauteur bottom-up

La hauteur n'est jamais devinée. Elle se propage du plus petit au plus grand :

```
hauteur carte   = f(lignes de titre, ligne badge, lignes de description wrappée) + padding
hauteur rangée  = max(hauteur des cartes de la rangée)          ← alignement
hauteur bande   = Σ hauteurs de rangées + gouttières + en-tête
viewBox final   = (0 0 CANVAS_W  hauteur totale cumulée)
```

C'est ce qui garantit qu'aucune description ne déborde verticalement hors de sa carte, quel que
soit le volume de texte fourni.

### 2.5 Sonde géométrique (`tests/layers_geometry.rs`)

Deux tests d'intégration parsent le SVG généré et vérifient **mathématiquement** les invariants :

1. `dense_layers_matrix_has_no_overflow_no_overlap` — matrice dense de bandes **6 / 5 / 4 / 4 / 11**
   items fournis uniquement avec leurs textes sémantiques, sans aucun indice de taille :
   - **(a)** aucun texte ne dépasse les bords de sa carte ;
   - **(b)** aucun badge ne chevauche un titre ;
   - **(c)** aucune carte ne chevauche une autre carte ni ne sort de sa bande.
2. `dense_bands_wrap_into_multiple_rows` — vérifie que les bandes denses produisent bien plusieurs
   sous-lignes (et non une rangée unique compressée).

Ces tests ont une valeur de régression réelle : ils ont détecté un bug de gouttière interne
(la largeur utile de bande n'était pas retranchée du calcul de `card_w`, poussant la dernière carte
de 18 px hors du cadre) qui a été corrigé avant fusion.

---

## 3. Résultat mesuré

`docs/earnest_crates_layers.svg` — généré par
[`crates/earnest-svg/examples/crates_layers.rs`](../crates/earnest-svg/examples/crates_layers.rs) :

| Métrique | Valeur |
|---|---|
| Taille | 20 406 octets |
| `viewBox` | `0 0 1200 1738` |
| Éléments `<rect>` | 102 |
| Éléments `<text>` | 105 |
| Crates représentés | 30 |
| `clipPath` | **0** (aucune troncature) |

Régénération :

```powershell
cd crates\earnest-svg
cargo run --example crates_layers
```

---

## 4. Validation

```powershell
cd crates\earnest-svg
cargo test --all-targets                        # 10/10 verts
cargo clippy --all-targets -- -D warnings       # 0 avertissement
```

Sortie de référence :

```
running 2 tests
test dense_bands_wrap_into_multiple_rows ... ok
test dense_layers_matrix_has_no_overflow_no_overlap ... ok
test result: ok. 2 passed; 0 failed

running 4 tests
test bar_chart_renders_valid_svg_and_escapes_xml ... ok
test line_and_pie_charts_cleanly ... ok
test donut_gauge_and_scatter_render_valid_svg ... ok
test diagram_writes_file_with_nodes_and_arrows ... ok
test result: ok. 4 passed; 0 failed
```

---

## 5. Intégration core

`earnest-svg` est consommé par `earnest-core` comme n'importe quelle autre crate interne :

| Point d'intégration | Emplacement |
|---|---|
| Dépendance Cargo | `earnest-core/Cargo.toml` → `earnest-svg = { path = "../crates/earnest-svg" }` |
| Déclaration de l'outil | `earnest-core/src/tools/mod.rs` → `create_svg` |
| Parseurs tolérants (petits modèles) | `earnest-core/src/engine/react.rs` → `parse_layers_spec`, `parse_kpi_grid_spec`, `parse_timeline_spec`, … |
| Appel effectif | `earnest-core/src/engine/react.rs` → `earnest_svg::create_svg(&out_path, &spec)` |

Les parseurs acceptent plusieurs formulations (camelCase, snake_case, alias `couches`/`stack`)
afin qu'un petit modèle n'ait pas à deviner le schéma exact.
