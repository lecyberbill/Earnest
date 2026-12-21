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

### Run 4 — Lot 1–3 Tools & Live HITL E2E (`2026-12-01`)
- **Output directory**: `C:\Users\lecyb\Documents\Earnest\e2e_tools_test\`
- **Goal**: End-to-end validation of the newly added file, document, planning, subagent, HITL, diagnostic, and KB tools over live SSE (`/api/run/stream`).
- **Execution trace highlights**:
  1. `update_plan` emitted live `plan_update` SSE events (`0/4` → `1/1 done`).
  2. `eval_expr` evaluated `(125 + 75) * 1.2` → `240.0` deterministically.
  3. `create_xlsx` (`2,283 B`) + `read_xlsx` extracted sheet `Metrics` with Markdown table formatting (`| Outil | Score | ...`).
  4. `create_pdf` (`1,495 B`) + `read_pdf` extracted `"Validation Lot 1-3\nContenu\nTous les outils fonctionnent."`.
  5. `find_files` (`**/*`) listed both artifacts; `move_file` renamed `note.pdf` → `note_archive.pdf` (`1,495 B`).
  6. `ask_user` paused the run with SSE `event: ask_user` (`ask_48749e8415`), received `"Oui"` via `POST /api/run/answer` (`200 {"resolved":true}`), and `delete_file` removed `suivi.xlsx` (`2,283 B` deleted, confirmed absent via `list_dir`).
  7. `spawn_subagent` (`role: "verifier"`, `max_steps: 4`) streamed `[subagent:verifier]` steps and executed `check_diagnostics` on `crates/expr-eval` (`exit 0`) and `kb_list_products` (4 BCPE products).

---

### Run 5 — Stress & Edge-Case Validation (`2026-12-01`)
- **Output directory**: `C:\Users\lecyb\Documents\Earnest\e2e_stress_test\`
- **Verified scenarios**:
  1. **`paranoid_mode` + `eval_expr` edge cases**: `1 / 0` returned `{"status":"error","error":"division by zero"}` without panic; `(10 + 5) * 3` returned `45`; `delete_file` and `list_dir` were blocked (`"status":"blocked"`).
  2. **`ask_user` + `POST /api/run/abort`**: Calling `/api/run/abort` while `ask_user` was paused unblocked the run immediately (`12.82 s` total elapsed instead of waiting for the `300 s` timeout).
  3. **`create_docx` + `read_docx`**: Created `rapport.docx` (`2,342 B`) and extracted `"Stress Test\nContenu DOCX validé."`.
  4. **`git_branch`, `check_diagnostics`, `kb_search`**: `git_branch(action="list")` returned `* master` / `refactor/rename-earnest`; `check_diagnostics("crates/earnest-browser")` succeeded; `kb_search` queried BCPE cleanly.
  5. **`read_image` (vision)**: Analyzed `src-tauri/icons/128x128.png` via multimodal `ChatMessage` and returned an accurate description of the two interlocking sky-blue and golden-yellow rings.

---

### Run 6 — Browser CDP & Vision E2E (`2026-12-01`)
- **Goal**: Validate full headless browser automation (`browser_open`, `browser_wait`, `browser_scroll`, `browser_eval`, `browser_screenshot`, `browser_close`) + `read_image` against live Operation Center (`http://127.0.0.1:8106/`).
- **Verified execution**:
  - `browser_open` connected via Edge CDP (`port 53510`) and returned the indexed DOM snapshot.
  - `browser_wait` (`300 ms`), `browser_scroll` (`down`, `250 px`), and `browser_eval` (`document.title` → `"Earnest • Station d'Opérations Agentiques"`) all succeeded.
  - `browser_screenshot` wrote `cockpit.png` (`85,378 B`), `browser_close` closed cleanly, and `read_image` produced a detailed French visual description of the Earnest web UI.
  - `update_plan` closed at `3/3 done`.
- **3 production bugs uncovered by Runs 4–6 & fixed**:
  - **`tiny_http` SSE buffering (`earnest-core/src/server/mod.rs`)**: `ChannelReader` + `Response::new` buffered SSE frames up to 8 KB / EOF, delaying `init`, `plan_update`, and `ask_user` delivery. Replaced `/api/run/stream` transport with `req.into_writer()`, `write_all`, and immediate `flush()` per event.
  - **CDP `/json/list` `HTTP/1.0` rejection (`crates/earnest-browser/src/cdp.rs`)**: `http_get_local` sent `HTTP/1.0`, causing modern Edge/Chrome DevTools ports to close with 0 bytes (`EOF while parsing a value`). Switched `http_get_local` to `HTTP/1.1`.
  - **Windows browser binary order (`crates/earnest-browser/src/lib.rs`)**: Prioritized `msedge.exe` ahead of `chrome.exe` on Windows where Chrome DevTools startup timed out.

---

### Run 7 — Earnest IDE Dual-Head (`Mode 3 → Mode 2`) Full-Stack Product Build (`TaskFlow`, `2026-12-03`)
- **Target workspace**: `D:\Projet\TaskFlow\`
- **Goal**: Validate **Earnest IDE** end-to-end in real dual-head production conditions (**Mode 3 Architecture** → human seal → **Mode 2 Constrained** with **Extended Autonomy** enabled) building a complete full-stack web application from an empty repository.
- **Execution highlights**:
  - **Mode 3 (Architect)**: Designed a zero-dependency Python 3.10+ stdlib architecture (`ThreadingHTTPServer`, `sqlite3` WAL, REST JSON API, vanilla dark-mode Kanban + timer UI) and sealed **14 contracts (`C1–C14`)** across `taskflow/` (`__init__.py`, `db.py`, `service.py`, `api.py`, `server.py`), `static/` (`index.html`, `styles.css`, `app.js`), and `tests/` (`conftest.py`, `test_db.py`, `test_service.py`, `test_limits.py`, `test_api.py`, `test_ui.py`, `test_e2e.py`).
  - **Mode 2 (Executor)**: Executed an 8-phase `update_plan` (`0/8` → `8/8`), validated all **14/14 contracts** through the shadow worktree & integrity gate, and autonomously diagnosed and logged a Windows shadow-sandbox `subprocess` pipe-handle issue (`WinError 50/6`) into `earnest-bcpe`.
- **Independent live product verification**:
  - `py -3 -m pytest -q` in `D:\Projet\TaskFlow`: **14/14 passed** (`3.15 s`).
  - Live server `py -3 -m taskflow.server --port 8078`:
    - `GET /` → `200` (`2,826 B`, `TaskFlow` HTML UI served)
    - `POST /api/tasks` → `201` (`id: 1`, `status: "todo"`, `priority: "high"`, `estimated_minutes: 30`)
    - `GET /api/stats` → `200` (`{"total": 1, "by_status": {"todo": 1, "doing": 0, "done": 0}, "total_tracked_seconds": 0, "total_estimated_minutes": 30}`)
    - `DELETE /api/tasks/1` → `204`

---

### Run 8 — Dynamic Ollama `num_ctx` Auto-Backoff & `inkling-2-mini:latest` (`2026-12-03`)
- **Inference host**: Aurora (`192.168.1.165:11434`, Ollama `0.40.19`, AMD Radeon AI PRO R9700 `gfx1201`)
- **Model**: `inkling-2-mini:latest` (`inkling2_loop`, `26.1B`, `17 GB` + `641 MB` vision + `749 MB` `dflash`/MTP)
- **Issue uncovered**: With `num_ctx=65536` hardcoded in `chat_ollama`, Ollama returned `HTTP 500` (`out of memory` / `failed to allocate ROCm0 buffer of size 1652269056`), whereas `num_ctx=32768` runs 100% in VRAM (`29.57 GB / 34.21 GB`, 0% RAM offload).
- **Fix implemented (`earnest-core/src/llm/client.rs` & `earnest-ide/core/src/llm/client.rs`)**:
  - Hardware-agnostic OOM detection (`500` / `503` + `out of memory`, `failed to allocate`, `cudamalloc`, `hipmalloc`, `unable to allocate`, `insufficient memory`, `vram`, `terminated`) with automatic context step-down (`65536` → `32768` → `16384` → `8192`) and per-`(base_url, model)` caching (`OLLAMA_SAFE_NUM_CTX`).
  - Cloud / OpenAI-compatible API backends (`chat_openai`) remain completely uncapped.
- **Verified results**:
  - Live `earnest-core` run **without** `EARNEST_OLLAMA_NUM_CTX`: automatically stepped down to `32768`, executed `eval_expr("6 * 7")` → `42` (`32.68 s`, `22,380` tokens).
  - Live `earnest-core` Goal Mode run (`EARNEST_OLLAMA_NUM_CTX=32768`): `update_plan` (`0/2` → `2/2`), `eval_expr("(48 + 12) * 2.5")` → `150.0`, `find_files` (`7` `.rs` files), plus autonomous `terminal_exec` cross-check (`63.57 s`, `99,194` tokens).
  - Operation Center desktop (`earnest-desktop.exe`) interactive audit run (`suivi_ops.xlsx`, browser + vision, `ask_user`, PDF/archive): passed smoothly on `inkling-2-mini:latest`.

---

### Run 9 — Dual-Head IDE (`deepseek-flash` + `inkling-2-mini:latest`) `dag_engine` E2E & Mode 1 Autonomous Dual-Head (`2026-12-04`)
- **Dual-head setup**: Architect (`DeepSeek Cloud / deepseek-flash`) + Local Worker (`inkling-2-mini:latest` on Aurora, `num_ctx=32768`, 100% VRAM).
- **Hardening landed during live E2E**:
  - `earnest-ide/core/src/server/mod.rs`: `sync_dual_head_active_model` on `review_approve`, `set_mode`, `run/stream`, and `mode1_delegate_*`; removed duplicate `GET /api/ide/kv_state` inside `POST` handler; SQLite `app_settings` fallback for `earnest_gov_llm_pair`.
  - `earnest-ide/core/src/engine/react.rs`: preserved Ollama `reasoning_content`; fixed `tool_cache` invalidation across `.ide/shadow_worktree/`; added `apply_begin_patch_hunks` (`*** Begin Patch` support) and `check_write_code_clobber`; added `supervise_dual_head_end_of_run` (Mode 2) and **Mode 1 Autonomous Dual-Head** (`delegate_to_worker` + `supervise_mode1_end_of_run`).
  - `earnest-ide/core/src/governance/shadow.rs`: stripped `.ide/shadow_worktree/` prefix in `normalize_rel_path`.
  - `earnest-ide/ui/js/app.js` & `index.html` & `i18n.js`: SSE `status: "success"` completion fix, `hydrateGovLlmPair()`, Mode 1 Dual-Head checkbox + `🚀 Delegate` button + `mode1_delegate` approval modal.
- **Delivered `dag_engine` (`D:\Projet\workspace`) verification**:
  - `cargo test`: **10/10 passed** (`1` unit + `9` integration: cycles/missing deps, diamond order, max concurrency, retries, cascade cancellation, deterministic JSONL WAL, truncated tail & crash recovery).
  - `cargo clippy --all-targets -- -D warnings`: **0 warnings**.
  - Standalone native E2E (`real_e2e_dag.rs`): `158.48 ms`, `max_concurrency=2` verified, `17` WAL JSONL lines written and replayed (`E2E_REAL_OK`).

---

### Run 10 — Mode 1 Autonomous Dual-Head Evolution & Real CI/CD Pipeline E2E (`2026-12-04`)
- **Workflow tested**: Mode 1 Dual-Head (`Phase 1` interactive framing on `DeepSeek Cloud` → `delegate_to_worker` HITL confirmation → `Phase 2` autonomous execution on `inkling-2-mini:latest` supervised by `DeepSeek Cloud`).
- **Task delivered on `D:\Projet\workspace` (`dag_engine`)**:
  - `src/graph.rs`: added deterministic `Dag::to_mermaid(&self) -> String` (sorted `BTreeMap` nodes, sorted `dependencies` edges, `#quot;` escaping, `"flowchart TD\n"` on empty graph).
  - `src/engine.rs`: added pure `Engine::dry_run(&self) -> Result<Vec<String>, EngineError>` (no WAL writes, no threads, no `unwrap`/`allow`).
  - `tests/integration_tests.rs`: added `c14_mermaid_export_is_deterministic` through `c19_dry_run_does_not_write_wal`.
- **Supervisor & recovery observed**:
  - Phase 1 framing completed in `7.3 s` (`23,935` tokens).
  - During Phase 2, `supervise_mode1_end_of_run` intervened twice (`1/3` and `2/3`) to guide chunked `write_file(..., append: true)` test writing; Worker self-corrected `c15` assertion, ran `cargo fmt`, and Supervisor closed with `DELIVERED`.
- **Verified results**:
  - `cargo test`: **16/16 passed** (`1` unit + `15` integration `c3..c19`, `0.04 s`).
  - `cargo clippy --all-targets -- -D warnings`: **0 warnings**.
  - `cargo fmt --check`: **exit 0**.
  - Real 9-task CI/CD pipeline (`examples/real_case.rs` via `cargo run --example real_case`): verified deterministic `to_mermaid()`, canonical `dry_run()` order vs concurrent `run()`, plus `Cycle` and `MissingDependency` error handling.
- **Additional UI hardening**: `earnest-ide/ui/js/components/kb-view.js` hardened (`try/catch` around `bindEvents()`, removed duplicate `loadProducts()` call, `AbortSignal.timeout(8000)` on `/api/ide/kb/*`).

---

### Run 11 — Node.js 24 E2E (`node_chat` Failover & `Breakout-Arcade` Dual-Head `deepseek-flash` + `qwen3.8:27b`) & IDE Vision/Shadow Hardening (`2026-12-04`)
- **Node.js 24 (`v24.3.0`) E2E runs**:
  - **`D:\Projet\node_chat`** (HTTP + SSE `EventSource` + JSONL persistence + dark-mode UI, zero external npm deps): delivered (`run_4061f3ca3a21`, `152 s`, `215,642` tokens), **`8/8` `node --test` passed** (`329 ms`). Unplanned resilience test: because `ollama_aurora` had `is_enabled = 0`, `sync_dual_head_active_model` left `deepseek_cloud` (`priority = 0`) active and the run completed cleanly via automatic failover.
  - **`D:\Projet\Breakout-Arcade`** (*Casse-Briques Néon*, Node 24 ESM + HTML5 `<canvas>` + JSON top-10 leaderboard): after enabling `ollama_aurora` (`qwen3.8:27b`), Mode 1 Dual-Head (**DeepSeek Cloud** Architect + **Aurora `qwen3.8:27b`** local Worker) delivered `run_8f51ff9ed74d` (`479,981 ms` / `~8 min`, `359,879` tokens), **`15/15` `node --test` passed** (`109 ms`), verified visually in browser.
- **IDE hardening landed**:
  - `earnest-ide/core/src/governance/shadow.rs`: replaced `!stdout.contains("1 passed")` with `has_any_passed_tests(&stdout)` in `zero_tests_trap` so `cargo test` crates with `Doc-tests ... running 0 tests` pass cleanly when unit/integration tests pass.
  - `earnest-ide/ui/js/app.js` & `earnest-ide/core/src/server/mod.rs`: disabled providers (`!m.is_enabled`) are marked `(désactivé)` (`disabled = true`) in `chatModelSelect` and Dual-Head selectors, and `sync_dual_head_active_model` logs an explicit warning when a configured head is disabled/missing.
  - **Clipboard Image Paste (`Ctrl+V`) & DeepSeek Files API**:
    - `earnest-ide/ui/index.html` & `app.js`: added `#agent-image-preview` thumbnail chips (up to 4 pasted images) and `images` payload support on `/api/ide/run/stream`.
    - `earnest-ide/core/src/server/mod.rs` & `engine/react.rs`: added `ReActEngine::run_with_callback_and_images` attaching pasted images to the initial user `ChatMessage`.
    - `earnest-ide/core/src/llm/client.rs`: added `POST /files` (`multipart/form-data`, `purpose=user_data`) upload + SHA-256 `file_id` cache for DeepSeek (`{"type": "file", "file": {"file_id": ...}}`), preserving `image_url` for other OpenAI-compatible vision providers and `images` for Ollama.

---

### Run 12 — Aurora `qwen4:35b-a3b` Deployment (`Ollama 0.40.21`), Native `fact_check` & Mode 1 `diskmap_pro` (`2026-12-05`)
- **Aurora (`192.168.1.165`) Upgrade & Validation**:
  - Upgraded Ollama `0.40.19` → `0.40.21` (`ROCm0` AMD Radeon AI PRO R9700 `31.9 GiB`), configured `OLLAMA_CONTEXT_LENGTH=65536` and `OLLAMA_KEEP_ALIVE=30m` alongside `OLLAMA_FLASH_ATTENTION=1` and `OLLAMA_KV_CACHE_TYPE=q8_0` (MTP speculative decoding active via `--spec-type draft-mtp --spec-draft-n-max 4`).
  - Pulled `qwen4:35b-a3b` (`36 GB`) onto NVMe, verified **`100% GPU`** (`22 GB`, `CONTEXT 65536`, `25,160,323,072 B` / `~23.43 GiB` VRAM via `rocm-smi`), `/api/chat` (`think: "low"`): `58` tokens in `0.762 s` (**`76.1 tok/s`**), registered as `provider_qwen4_35b_a3b` in `data.db`.
- **Platform Upgrades (`earnest-core` & `earnest-ide/core`)**:
  - `web.rs`: parallel multi-source `search_web` with RRF (`DuckDuckGo HTML`, `Bing RSS` + `filter_relevant_results`, `HackerNews Algolia`, `GitHub Repos`, `crates.io`, `Wikipedia EN` with short-query retry), SSRF guard (`is_safe_public_http_url`), and 1-shot `fact_check` (parallel deep-fetch via `web_reader` + local `LLMRouter` synthesis).
  - `llm/client.rs`: uncapped DeepSeek Cloud (`max_tokens: 65536`) and Ollama (`num_predict: -1` by default) to prevent mid-file truncation on long generations.
  - `earnest-ide/core/src/engine/react.rs`: fixed `ask_user_question` loop exit (`'react_loop` + `break 'react_loop;`) so HITL clarification stops on turn 1 instead of looping `max_steps`.
  - `earnest-ide/ui`: added `📎` + Drag & Drop image attach (`attachImageFiles`), live `.run-model-badge` + real `backend_used` persisted to `runs.model`, `🌐 Preview` live web server modal (`/api/ide/preview/start|stop`), 1-click Markdown run export, and 24h `expires_after` TTL on DeepSeek `/files`.
- **Mode 1 Dual-Head E2E (`D:\Projet\diskmap_pro`, WinDirStat clone, Node 24 ESM)**:
  - Phase 1 framing (`deepseek_cloud`, `run_d4620cfab517`): `24.5 s` (`43,849` tokens) → Phase 2 execution on `provider_qwen4_35b_a3b` (`run_9ae13b07b7cd`) + `deepseek-flash` supervisor: **`763,886 ms` (~12.7 min)**, **`858,315` local tokens (`0 €`)** + **`3,916` cloud tokens** (`DELIVERED`).
  - `qwen4:35b-a3b` generated all 9 files, isolated `scanner` tests (`10/10`), fixed an FNV-1a modulo-360 hue collision (`.mp4` vs `.zip`) with a 32-bit avalanche finalizer, added `server.closeAllConnections?.()` for `fetch()` keep-alive sockets, and autonomously diagnosed and fixed the infinite `layoutStrip` loop in both `src/treemap.js` and `public/js/treemap-client.js`.
  - **Preview Live follow-up 1 (`deepseek_cloud`, `30.3 s`, `288,486` tokens)**: caught a DOM ID mismatch (`file-tree-body`/`tab-files`/`tab-largest` in `app.js` vs `tree-body`/`.tab[data-tab]` in `index.html`), fixed `app.js`, added 6 static DOM-coherence tests (with `DYNAMIC_CLASSES` filtering), and recorded BCPE `earnest/dom-id-mismatch-null-typeerror` (#16).
  - **Preview Live follow-up 2 (`deepseek_cloud`, `run_bfd99fb2187c`, `20.5 s`, `213,277` tokens)**: fixed `Cannot read properties of undefined (reading 'match')` in `lighten(color, ...)` / `drawCushionRect()` when tree nodes lack `.color` (`26/26` tests passed).
  - **Verified**: `node --check` on all 7 `.js` files + `node --test` → **`26/26` passed, `0` failed** (`10` scanner + `5` treemap + `5` HTTP server on `:0` + `6` DOM coherence, `145 ms`).

---

### Run 13 — Native SVG/Image Office & PDF, Dynamic Ollama Effort & `idml_tool` Mode 3→Mode 2 Stress Test (`2026-12-06`)
- **Operations Center (`earnest-core` & `ui/`)**:
  - **Native Image & SVG Embedding (`create_docx` & `create_pdf`)**: added `DocxImage` (`PNG`/`JPEG` OpenXML media + caption) in `crates/earnest-office/src/docx.rs`, `ERGB` `/FlateDecode` RGB support in `crates/earnest-pdf` (zero external deps preserved), `png_to_ergb` + `resvg 0.45.1` (`2×` HiDPI PNG rasterization with cached `OnceLock` system `fontdb`) in `earnest-core/src/engine/react.rs`, and `PNG/JPEG/SVG` schema docs in `earnest-core/src/tools/mod.rs`.
  - **Dynamic Thinking Effort & `preserve_thinking`**: added `inspect_ollama_think_caps` (`/api/show` `thinking.values` + `thinking.default` cache) and `GET /api/models/effort?routing=...` in `earnest-core`, dynamic `#effort-selector` refresh in `ui/js/components/run-console.js` (supporting `off`, `low`, `medium`, `high`, `xhigh`, `max` on `qwen4:35b-a3b`), and `"preserve_thinking": true` in `chat_ollama` across both `earnest-core` and `earnest-ide/core`.
  - **Plan Panel Auto-Completion**: `ui/js/components/run-console.js` (`renderPlanPanel`) auto-finalizes remaining `pending`/`in_progress` steps to `done` (`✅`) when SSE `completed` fires.
  - **E2E Article Run (`run_fcbd755f43a5` + `run_886757260851`)**: `inference_advances_2026.md` (`190,452 ms`, `380,061` tokens) + `create_svg` charts (`run_886757260851`, `100,731 ms`, `243,850` tokens).
- **Earnest IDE (`earnest-ide/core` & `earnest-ide/ui/`)**:
  - **Preview Live Escape Hatch**: added `8 s` `AbortController` timeout + `Escape` cancel/stop in `earnest-ide/ui/js/app.js`, and `TcpStream::connect_timeout(150 ms)` + `child.try_wait()` early-exit detection + lock-free `kill()`/`wait()` in `earnest-ide/core/src/server/mod.rs`.
  - **Mode 1 Phase 2 Escalation**: exposed `ask_architect` to the local Worker when `is_mode1_bicephale_enabled() && mode1_deleg.active` with `[BRIEF ARCHITECTE]` context and `write_file`/`edit_file` guidance.
  - **`write_code` Ergonomics & Diagnostic Prioritization**: prioritized `target`/`replacement` over `patch`, added `edits: [...]` multi-edit + `start_line`/`end_line` line-range replacement in `write_code` (`tools/mod.rs` & `engine/react.rs`), and added `prioritize_diagnostic_output` in `governance/shadow.rs` so `error[...]` / `FAILED` blocks always surface above warnings before the `8,000`-char cap.
  - **WebView2 Anti-Freeze (`earnest-ide/ui/js/app.js`)**: throttled live `token` streaming to `100 ms` with JS-side batch merging (`_buf`), lazy-rendered long `thought` blocks (`900`-char preview, full Markdown on `+ Voir plus`), and capped `assistantBubble` trace nodes at `140`.
- **Mode 3 → Mode 2 Stress Test (`D:\Projet\idml_tool`, 0-dep IDML generator, 17 invariants `C1–C17`)**:
  - After `write_code` `edits` + `stage_only` fixes, `run_6223e08bf0f6` (`qwen4:35b-a3b` + `deepseek-flash` supervisor) completed in `60,328 ms` (`47` steps, `258,905` tokens, `DELIVERED`, `merged_to_workspace: true`).
  - **Verified & Opened in Adobe InDesign**: aligned `package.rs`, `spread.rs` (`bounds_to_transform`, `fmt_anchor`), `zipw.rs` (missing `time` field in ZIP headers), and `xml.rs` (`XmlWriter::raw`) to `ref.idml` (`DOMVersion="21.5"`, `<Document xmlns:idPkg=...>`, `Resources/*`, `MasterSpreads/*`, `Spreads/*`, `Stories/*`, `XML/BackingStory.xml`). `cargo test` → **`23/23` passed, `0` failed** (`20` unit + `1` integration `tests/readback.rs` + `2` doc-tests); `out.idml` (`4` pages, `5` stories, `20` ZIP entries, `zipfile.testzip() = None`) **opened cleanly in Adobe InDesign**.

---

### Run 14 — IDE Dual-Head Reliability, Non-Destructive Shadow & `SVG_Studio` / `PulseDB` E2E (`2026-12-07`)
- **Earnest IDE Reliability & UX Upgrades**:
  - **Ollama Effort Fallback & `ANTI-STALL`** (`earnest-ide/core/src/llm/client.rs` & `engine/react.rs`): cached `/api/show` `thinking.values` with safe `xhigh`/`max` → `high` fallback; added `effective_think_effort_after_stalls` (automatic step-down `high/xhigh/max → medium → low → off` across consecutive no-tool turns) and reduced Dual-Head stall escalation threshold from `5` to `3`.
  - **Live SSE Heartbeat** (`earnest-ide/core/src/server/mod.rs` & `earnest-ide/ui/js/app.js`): emitted `event: heartbeat` every `2 s` during silent compilation/inference phases (`phase`, `step`, `elapsed_s`) rendered in `.ide-live-heartbeat`.
  - **Governance & Shadow Fluidity** (`earnest-ide/core/src/governance/invariants.rs`, `shadow.rs`, `engine/react.rs`):
    - Added `#[serde(default = "default_probe_runner")]` (`"cli_exec"`) on `ProbeSpec::runner` and zero-dep `node --test` detection in `detect_project_verification_commands` (without requiring `node_modules`).
    - Added `check_html_js_dom_coherence` in `run_shadow_check` to catch orphan `getElementById`/`querySelector('#...')` references across `.html` and `.js`.
    - Tightened `check_write_code_clobber` (`< 50%` on files `> 40` lines).
    - Removed destructive `git reset --hard HEAD` on probe failure in `shadow_worktree`, included `prioritize_diagnostic_output(stdout)` in `error_message` when `stderr` is empty, added `350 ms` non-blocking pipe drain in `run_command_with_timeout` (avoiding hangs when test children leak pipes), honored stringified `files` + per-item `stage_only` + optional/auto-inferred `target_contract_id`, and triggered proactive Architect consultation (`guidance`) at `consecutive_failures == 2`.
  - **KB Edit & Rust Preview Live** (`earnest-ide/core/src/server/mod.rs` & `ui/js/components/kb-view.js`): fixed `/api/ide/kb/update` omitting immutable `product_id` from SQL `UPDATE`, disabled `#kb-new-product` in edit mode, and added `Cargo.toml` + `src/main.rs` (`cargo run --quiet`) support in `/api/ide/preview/start`.
- **Dual-Head E2E Validation (`qwen4:35b-a3b` + `deepseek_cloud`/`deepseek-flash`)**:
  - **`D:\Projet\SVG_Studio`** (Node.js 24 ESM, 0 npm deps, 10 contracts `C1–C10`): delivered all 13 files; `node --test` → **`17/17` passed, `0` failed** (`229 ms`, including HTTP CRUD, path traversal `403`, `SIGTERM` server shutdown, DOM ID coherence, SVG export).
  - **`D:\Projet\PulseDB`** (Rust 100% `std` Time-Series engine + HTTP/1.1 + SSE + HTML/JS dashboard, 12 contracts `C1–C12`): continuation run `run_d1f7c61c2b2e` completed in `199,575 ms` (`589,997` local tokens at `0 €` + `2,228` cloud tokens, `12/12` contracts merged); `cargo test` → **`11/11` passed, `0` failed** (`8` unit + `3` integration, `0.08 s`); `cargo clippy --all-targets -- -D warnings` → **0 warnings** (`0.30 s`).

---

### Run 15 — IDE UI Anti-Freeze during Token Streaming & Explorer Tree Resilience (`2026-12-20`)
- **Root causes fixed (`earnest-ide/ui/js/app.js`, `earnest-ide/ui/index.html`)**:
  - **SSE event-loop starvation**: buffered events were processed in one microtask chain without yielding, freezing clicks/fetches (file tree, logs, diagnostics) and making the SSE stream look disconnected. The loop is now time-sliced (`performance.now()` budget ~12 ms, `await setTimeout(0)`), normalizes `\r\n`, supports multi-line `data:` fields, caps the residual buffer at 4 MB, and cancels the `ReadableStream` reader in `finally`.
  - **Token DOM churn**: replaced the unbounded per-token span/queue DOM updates with a single `.live-token-stream` box holding two fixed spans (`tok-think` / `tok-content`), text capped at 6,000 chars, flushed every ~80 ms; removed per-token `querySelector` probes and model-badge writes (only updated when the backend changes).
  - **Layout thrash**: auto-scroll is now conditional (`chatAutoScroll`, only when the user is near the bottom) and write-only (`scrollTop = 1e9`); added CSS containment on `#agent-chat-stream`, `#tree-root` and `.live-token-stream` plus `overflow-wrap:anywhere`.
  - **Connection pressure**: stream URL now uses `window.__EARNEST_IDE_API__` (fixes Tauri dev port mismatch), the second PTY `EventSource` is lazy-initialized, and `pollIdeLogs` only polls while the Logs tab is active.
  - **Explorer tree**: safe DOM construction (no unescaped `innerHTML`), 1,000-entry cap per directory with overflow notice, 8 s fetch timeout + retry button, tree reload deferred while an agent run is active, and expansion recovery if the tree is replaced mid-load.
- **Verified**: `node --input-type=module --check` on `earnest-ide/ui/js/app.js` exits `0`; no Rust server change required (assets are served from `earnest-ide/ui` on disk first; rebuild/restart Tauri binaries when using the embedded copies).

---

## 2. Supporting Cargo, Node & Release Build Suites

| Crate / Target | Test / Build Result | Notes |
|---|---|---|
| `crates/earnest-db` | **5 unit + 10 integration OK** | Zero external deps (`../kv-wal-engine`), Clippy `-D warnings`: **0 warnings** (`#![forbid(unsafe_code)]`) |
| `crates/earnest-pdf` | **7 integration + 1 doctest OK** | Clippy `-D warnings`: **0 warnings** |
| `crates/earnest-svg` | **4 integration OK** | Clippy `-D warnings`: **0 warnings** |
| `crates/earnest-office` | **1 unit + 3 integration OK** | Includes `roundtrip_docx_and_xlsx` |
| `crates/expr-eval` | **35 unit + 21 integration + 5 doctests OK** | Exposed via `eval_expr` tool |
| `crates/earnest-browser` | **2 unit OK** | `HTTP/1.1` CDP + Edge priority |
| `crates/js-syntax-check` | **6 unit + 6 integration + 1 doctest OK** | Exposed via `check_js_syntax` / `check_diagnostics` |
| `earnest-core` | **34 unit tests OK** | Includes `rrf_merge_deduplicates_and_boosts_multi_engine_hits`, `ssrf_guard_blocks_private_and_loopback_hosts`, `filter_relevant_results_drops_unrelated_bing_noise` |
| `earnest-ide/core` | **29 unit tests OK** | Includes `effective_think_effort_steps_down_on_stalls`, `check_html_js_dom_coherence_flags_missing_ids`, `has_any_passed_tests_ignores_empty_doctests_when_suite_passed`, `decodes_base64_with_optional_data_url_prefix`, `filter_relevant_results_drops_unrelated_bing_noise` |
| `earnest-ide/ui/js/i18n.js` | **`node --check` exit 0** | Full FR/EN keys for dual-head extended autonomy, Mode 1 Dual-Head & live HITL |
| `earnest-ide/ui/js/app.js` | **`node --check` exit 0** | `.ide-plan-panel`, `.ide-live-heartbeat`, `#llm-choose-mode1-bicephale`, `#btn-mode1-delegate`, `Ctrl+V`/Drag&Drop/`📎`, `.run-model-badge`, `🌐 Preview`, Markdown export |
| `earnest-ide/ui/js/components/kb-view.js` | **`node --check` exit 0** | Defensive `bindEvents()`, single `loadProducts()`, `8s` fetch timeout, disabled `product_id` on edit |
| `ui/js/components/run-console.js` | **`node --check` exit 0** | `#ask-user-banner`, `#plan-panel` auto-finalization, dynamic `#effort-selector` |
| `src-tauri` (`earnest-desktop`) | **`cargo build --release` OK** (`31.93 s`) | Includes `resvg` SVG/PNG/JPEG in `create_docx`/`create_pdf`, dynamic `Effort`, `preserve_thinking` |
| `earnest-ide/src-tauri` (`earnest-ide-desktop`) | **`cargo build --release` OK** (`34.90 s`) | Includes SSE heartbeat, `ANTI-STALL`, Rust auto-stage on missing `mod`, Mode 3 local `.ide/steps/` sharding, `shadow_target` orphan cleanup, `loadTree()` `DocumentFragment` fix |

---

## 5. Dual-Head Showcase — `gb-core` (`run_3338b1ec1d9c`, `2026-12-21`)
- **Workspace**: `D:\Projet\gb-core` (`#![forbid(unsafe_code)]`, edition 2021, `minifb 0.27` + `cpal 0.15`)
- **Worker Model**: `provider_a98aa77b` (`muse-glimmer-1.5:latest`, local `0 €`, `3,972,984` tokens, **`12m 24s`**)
- **Scenario**: Mid-flight contract rejection by user requesting addition of 4-channel Game Boy APU (`src/apu.rs` + `cpal 0.15` + `--no-audio` + unit tests).
- **Result**: Full Game Boy (DMG) emulator (`joypad.rs`, `timer.rs`, `apu.rs`, `mmu.rs`, `ppu.rs`, `cpu.rs`, `gb.rs`, `lib.rs`) merged via shadow worktree and verified green (`C1–C20`).
