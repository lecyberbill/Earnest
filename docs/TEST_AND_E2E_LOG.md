# Journal des Tests Unitaires, d'Intégration & Runs E2E (2026-11-29 → 2026-12-01)

Ce document consigne exclusivement les résultats de tests `cargo test` / `cargo clippy` et les traces de runs réels observés lors de la mise en place de `earnest-pdf`, `earnest-svg`, du durcissement du harness `earnest-core` et des hooks/commandes slash de `earnest-ide`.

---

## 1. Suites de tests Cargo & Clippy vérifiées

| Crate / Module | Commande | Résultat | Clippy (`-D warnings`) | Tests clés couverts |
|---|---|---|---|---|
| `crates/earnest-pdf` | `cargo test --manifest-path crates\earnest-pdf\Cargo.toml` | **7 intégration + 1 doctest OK** | **0 warning** | `xref_offsets_point_to_object_headers`, `french_accents_use_winansi_single_bytes`, `pdf_special_chars_are_escaped`, `long_document_paginates_with_page_footer`, `table_has_borders_header_color_and_alternating_rows`, `links_toc_jpeg_and_unicode_fallbacks_work_with_valid_xref` |
| `crates/earnest-svg` | `cargo test --manifest-path crates\earnest-svg\Cargo.toml` | **4 intégration OK** | **0 warning** | `bar_chart_renders_valid_svg_and_escapes_xml`, `line_and_pie_charts_render_cleanly`, `donut_gauge_and_scatter_render_valid_svg`, `diagram_writes_file_with_nodes_and_arrows` |
| `crates/js-syntax-check` | `cargo test --manifest-path crates\js-syntax-check\Cargo.toml` | **6 unitaires + 6 intégration + 1 doctest OK** | — | Validation `.js`, `.mjs`, `.cjs`, blocs `<script>` inline HTML |
| `earnest-core` | `cargo test --manifest-path earnest-core\Cargo.toml` | **27 unitaires OK** | — | `create_pdf_and_create_svg_dispatch_and_paranoid_block`, `post_edit_check_and_new_harness_tools_work` (JSON invalide, JS ESM invalide, `read_symbol`, `verify_tests` avec `workdir`, `restore_snapshot`, `inspect_test_diff_for_weakening`) |
| `earnest-ide/core` | `cargo test --manifest-path earnest-ide\core\Cargo.toml` | **25 tests OK** (14 lib + 1 `earnest_gov_mcp` + 6 `governance_tests` + 4 `json_repair_robustness`) | — | `hooks_and_custom_slash_commands_roundtrip_and_execute`, `merge_to_workspace_skips_ide_governance_files`, `exec_readonly_tool_prefers_shadow_worktree_in_constrained_mode` |

---

## 2. Traces de Runs E2E en Conditions Réelles (Operation Center)

### Run 1 — Vitrine PDF + SVG (`2026-11-30 19:15`)
- **Dossier** : `C:\Users\lecyb\Documents\Earnest\`
- **Livrables vérifiés sur disque** (total **14 779 octets**, 100 % Rust natif sans Python) :
  - `architecture_earnest.svg` — **2 593 o** (diagramme `lr`)
  - `tests_par_crate.svg` — **2 462 o** (barres)
  - `maturite_pipeline.svg` — **1 050 o** (jauge `92 %`)
  - `rapport_vitrine_earnest.pdf` — **8 674 o** (PDF 1.4 A4, 2 sections + tableau comparatif)

### Run 2 — `run_4764dc39d210` (`deepseek_cloud`, `2026-11-30 19:52 → 19:55`, `236 231` tokens)
- **Objectif** : validation E2E du harness (`read_symbol`, `edit_file` + `auto_check`, `restore_snapshot`, `git_status`, `verify_tests`, `create_svg`, `create_pdf`).
- **Livrables générés** : `demo_harness/bilan.svg` (**994 o**), `demo_harness/rapport_harness.pdf` (**5 623 o**, `%PDF-1.4` → `%%EOF`, TOC + `/Subtype /Link` + `→` / `>=`).
- **2 bugs réels découverts par ce run et corrigés (`b398ee3`)** :
  1. `node --check calc.js` sous Node v24.3.0 retournait `EXIT=0` sur un `.js` contenant `export` + faute de syntaxe (`return a + ;`). Corrigé dans `crates/js-syntax-check/src/js_check.rs` par re-vérification via `.mjs` temporaire si le `.js` contient `export ` ou `import `.
  2. `verify_tests` avec `workdir` utilisait `cd /d "..." && ...` incompatible avec PowerShell (`InvalidEndOfLine`). Corrigé dans `earnest-core/src/engine/react.rs` par `Set-Location -LiteralPath '...'; <cmd>` sous Windows.

### Run 3 — Audit Technique Complet (`2026-12-01 07:37 → 07:39`)
- **Dossier** : `C:\Users\lecyb\Documents\Earnest\audit_earnest\`
- **Résultats observés** :
  - `verify_tests` avec `workdir: "D:\Projet\Hernest"` a réussi du premier coup : `earnest-pdf` (**8/8**) + `earnest-svg` (**4/4**).
  - **Livrables vérifiés sur disque** :
    - `check_demo.js` — **84 o** (`export function ping() { return 42; }`)
    - `dossier_earnest.pdf` — **19 294 o** (`%PDF-1.4` → `%%EOF`, `Table des matières`, `/Subtype /Link`)
    - `repartition_crates.svg` — **1 840 o** (`donut` 3/4/9/11)
    - `score_fiabilite.svg` — **1 004 o** (`gauge` 100 %)
    - `triade_earnest.svg` — **2 937 o** (`diagram`)
- **2 améliorations issues de l'inspection visuelle & des logs (`695ded0`)** :
  1. Sur `triade_earnest.svg`, l'arc `Operation Center → WFL Engine` passait derrière la boîte `Earnest BCPE` et les libellés entre boîtes étaient rognés (`gap_x = 56 px`). Corrigé dans `crates/earnest-svg/src/diagram.rs` (arcs au-dessus des boîtes depuis le haut-centre, `gap_x = 88 px`, libellés rendus au-dessus avec fond pill).
  2. `RunReceipt` n'était émis qu'en `goal_mode` ; activé pour tout run dès `!receipt.is_empty()` dans `earnest-core/src/engine/react.rs`.
