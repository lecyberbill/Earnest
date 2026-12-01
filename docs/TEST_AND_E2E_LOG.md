# E2E Operation Center Runs & Verification Log (2026-11-30 → 2026-12-01)

This log documents the real end-to-end runs executed on **Operation Center** (`earnest-core`) during the rollout of `earnest-pdf`, `earnest-svg`, and the Rust harness guardrails, including exact disk deliverables, bugs uncovered in production conditions, and verified fixes.

---

## 1. E2E Runs Summary

### Run 1 — Native PDF & SVG Showcase (`2026-11-30 19:15`)
- **Output directory**: `C:\Users\lecyb\Documents\Earnest\`
- **Goal**: End-to-end validation of `create_svg` (`diagram`, `bar`, `gauge`) and `create_pdf` with zero Python/external binaries.
- **Verified deliverables on disk** (**14,779 bytes** total):
  | File | Size | Type / Content |
  |---|---|---|
  | `architecture_earnest.svg` | 2,593 B | `diagram` (`lr`): LLM/Agent → `earnest-core` → `earnest-pdf` & `earnest-svg` |
  | `tests_par_crate.svg` | 2,462 B | `bar`: 61 tests across `earnest-pdf`, `earnest-svg`, `earnest-core`, `earnest-ide` |
  | `maturite_pipeline.svg` | 1,050 B | `gauge`: 92 / 100 % ("Pipeline natif") |
  | `rapport_vitrine_earnest.pdf` | 8,674 B | PDF 1.4 A4: 2 sections + 5-tool comparison table |

---

### Run 2 — `run_4764dc39d210` (`deepseek_cloud`, `2026-11-30 19:52 → 19:55`, `236,231` tokens)
- **Goal**: Stress-test the new harness tools (`read_symbol`, `edit_file` + `auto_check`, `restore_snapshot`, `git_status`, `verify_tests`, `create_svg`, `create_pdf` with `include_toc` + `/URI` links).
- **Execution trace highlights**:
  1. `read_symbol` located `render_gauge_chart` (`crates/earnest-svg/src/charts.rs`, L359) without reading the whole file.
  2. `edit_file` injected a deliberate syntax error (`return a + ;`) into `demo_harness/calc.js` (ESM `export`), followed by fix + `restore_snapshot` (43 B restored cleanly).
  3. `verify_tests` ran `cargo test --manifest-path crates/earnest-svg/Cargo.toml` (**4/4 passed**).
  4. `create_svg` (`bilan.svg`, **994 B**) and `create_pdf` (`rapport_harness.pdf`, **5,623 B**, `%PDF-1.4` → `%%EOF`, TOC + `/Subtype /Link` + `→` / `>=`) generated cleanly.
  5. Note: `deepseek_cloud` also autonomously logged the Node ESM `.js` discovery into `earnest-bcpe` (`kb_propose`, `entry_id: 9`).
- **2 real bugs uncovered by this run & fixed (`b398ee3`)**:
  - **Node.js v24.3.0 ESM `.js` false positive**: `node --check calc.js` returned `EXIT=0` on an ESM file containing `export` + `return a + ;`, while `.mjs` returned `EXIT=1`. Fixed in `crates/js-syntax-check/src/js_check.rs` by re-checking `.js` files containing `export ` / `import ` via a temporary `.mjs` file.
  - **`verify_tests(workdir)` on Windows PowerShell**: `cd /d "..." && ...` failed with `InvalidEndOfLine` in PowerShell. Fixed in `earnest-core/src/engine/react.rs` using `Set-Location -LiteralPath '...'; <cmd>` on Windows.

---

### Run 3 — Full Technical Audit (`2026-12-01 07:37 → 07:39`)
- **Output directory**: `C:\Users\lecyb\Documents\Earnest\audit_earnest\`
- **Execution trace highlights**:
  - `git_status` + `workspace_map` + `read_symbol` (`run_node_check`) inspected the codebase with minimal token footprint.
  - `verify_tests` with `workdir: "D:\Projet\Hernest"` succeeded on the first try: `earnest-pdf` (**8/8**) and `earnest-svg` (**4/4**), **12/12 total**.
  - `restore_snapshot` + `read_file` restored `check_demo.js` (`export function ping() { return 42; }`). *(Note: `return ;` is valid JS syntax returning `undefined`, which the agent honestly reported instead of fabricating a failure.)*
- **Verified deliverables on disk**:
  | File | Size | Verified Properties |
  |---|---|---|
  | `check_demo.js` | 84 B | Restored valid ESM (`return 42;`) |
  | `dossier_earnest.pdf` | 19,294 B | `%PDF-1.4` → `%%EOF`, `Table des matières`, `/Subtype /Link` |
  | `repartition_crates.svg` | 1,840 B | `donut` (3 / 4 / 9 / 11 crates) |
  | `score_fiabilite.svg` | 1,004 B | `gauge` (100 %) |
  | `triade_earnest.svg` | 2,937 B | `diagram` (IDE → Core → BCPE / WFL) |
- **2 improvements triggered by visual & log inspection (`695ded0`)**:
  - **SVG skip-box arc & label clipping**: On `triade_earnest.svg`, the skip-box edge `Operation Center → WFL Engine` routed behind `Earnest BCPE` and adjacent edge labels clipped (`gap_x = 56 px`). Fixed in `crates/earnest-svg/src/diagram.rs` by routing skip-box arcs from top-center above the row, widening `gap_x` to `88 px`, and rendering edge labels above nodes with a background pill.
  - **`RunReceipt` visibility**: `RunReceipt` previously only emitted when `goal_mode` was enabled; updated in `earnest-core/src/engine/react.rs` to always emit whenever `!receipt.is_empty()` (files modified or `verify_tests` executed).

---

## 2. Supporting Cargo & Clippy Test Suites

| Crate / Module | Test Result | Clippy (`-D warnings`) |
|---|---|---|
| `crates/earnest-pdf` | **7 integration + 1 doctest OK** | **0 warnings** |
| `crates/earnest-svg` | **4 integration OK** | **0 warnings** |
| `crates/js-syntax-check` | **6 unit + 6 integration + 1 doctest OK** | — |
| `earnest-core` | **27 unit tests OK** | — |
| `earnest-ide/core` | **25 tests OK** (14 unit + 1 `earnest_gov_mcp` + 6 `governance_tests` + 4 `json_repair_robustness`) | — |
