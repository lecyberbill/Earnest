# EARNEST

<p align="center">
  <strong>E</strong>xperience-driven <strong>A</strong>gentic <strong>R</strong>untime & <strong>N</strong>ested <strong>E</strong>ngineering with <strong>S</strong>ealed <strong>T</strong>ruths
</p>

<p align="center">
  <em>The Verifiable Agentic IDE & Operating System: Spec-First Governance, Cryptographically Sealed Invariants, and Shadow Worktree Arbitration.</em>
</p>

<p align="center">
  <a href="https://github.com/lecyberbill/Earnest/actions/workflows/ci.yml">
    <img src="https://github.com/lecyberbill/Earnest/actions/workflows/ci.yml/badge.svg" alt="CI Status">
  </a>
  <img src="https://img.shields.io/badge/Rust-2024%20%2F%202021-orange?logo=rust" alt="Rust">
  <img src="https://img.shields.io/badge/Python-3.11+-blue?logo=python" alt="Python">
  <img src="https://img.shields.io/badge/Protocol-MCP%20Native-purple" alt="MCP Native">
  <img src="https://img.shields.io/badge/Security-SHA--256%20Sealed%20Invariants-green" alt="Security">
  <img src="https://img.shields.io/badge/UI-Vanilla%20%2B%20Tauri-informational?logo=tauri" alt="Tauri">
  <img src="https://img.shields.io/badge/License-MIT%2FApache--2.0-lightgrey" alt="License">

## 🚀 What's New in v0.2.0

- **LSP Code Atlas (`🗺️` + `atlas_query`)**: Real-time LSP symbol tree, hover docs, definitions, and cross-file references in the IDE sidebar and as a read-only agent tool.
- **Project Deliveries Stats (`📊 Stats`)**: Full-screen deliveries dashboard with clickable KPI tiles, model filters, per-project run history, separate `prompt_tokens`/`completion_tokens` persistence, and human-readable `Xh Ym Zs` run durations.
- **Dual-Head Badge (Modes 2 & 3)**: Clear clickable `⚙️ Worker • 🏛️ Archi` badge replacing the raw model dropdown when Dual-Head governance is active.
- **Engine & UI Hardening**: Strict `finish_task` tool discipline, fake tool-JSON detection, `grep_search` directory/timeout guards, WebView2 SSE pool isolation, and non-blocking startup auto-updater.
- **Bundled CLIs**: `earnest-env` and `earnest-diff-check` included in `Earnest-Suite-Setup.zip`.
</p>

---

## 💡 The Core Problem: Why Agentic Coding Breaks

Modern AI coding agents (Copilot, Cursor, autonomous CLI agents) suffer from a fundamental flaw: **stochastic drift and uncontrolled file mutation**. 

When an LLM writes code directly to your working tree:
1. It modifies files without mathematical guarantees.
2. It breaks existing edge cases and silently alters interfaces.
3. It self-validates through shallow confirmations without formal contract verification.

**EARNEST changes the paradigm:** An agent should **never** write directly to the working tree. Instead, software evolution must follow a **formal proof cycle** backed by cryptographic invariants and isolated git worktrees.

---
Ernet IDE
<img width="1725" height="1046" alt="image" src="https://github.com/user-attachments/assets/3a7d032b-e9e5-46a7-b35f-87bdfcb0b33d" />

Ernest Agent center 
<img width="1695" height="1013" alt="image" src="https://github.com/user-attachments/assets/f4589a73-e905-409e-a4e6-66c1b73954c4" />

<img width="1707" height="978" alt="image" src="https://github.com/user-attachments/assets/79342eef-8e01-4adc-9826-631788b48966" />


---
## 🏛️ Architecture: The EARNEST Triad

EARNEST is composed of three self-reinforcing, modular pillars:

```
                  ┌────────────────────────────────────────┐
                  │           EARNEST ECOSYSTEM            │
                  └──────────────────┬─────────────────────┘
                                     │
         ┌───────────────────────────┼───────────────────────────┐
         │                           │                           │
         ▼                           ▼                           ▼
┌──────────────────┐       ┌──────────────────┐       ┌──────────────────┐
│   EARNEST IDE    │◄─────►│   EARNEST CORE   │◄─────►│   EARNEST BCPE   │
│ (Governance UI)  │  MCP  │ (Agent Runtime)  │  RAG  │ (Experience KB)  │
└──────────────────┘       └──────────────────┘       └──────────────────┘
         │                           │                           │
  - Spec-First / Modes        - ReAct Engine              - Trial Feedbacks
  - Sealed Invariants         - Shadow Worktree           - Heuristics & Fixes
  - Human Circuit Breaker     - Cryptographic Arbiter     - Error De-duplication
```

### 1. 🛡️ EARNEST IDE (`earnest-ide`)
A specialized desktop & web cockpit for agentic governance:
- **Spec-First Lifecycle**: Enforces an explicit transition from **Mode 3 (Architecture & Invariants)** to **Mode 2 (Constrained Implementation)** and **Mode 1 (Unrestricted / Human)**.
- **Cryptographic Invariants Seal**: Invariants are hashed (`SHA-256`) and locked into `.ide/invariants.lock` with read-only OS permissions (`0o444`). Neither the agent nor unauthorized processes can mutate the contract without explicit human sign-off.
- **Shadow Worktree Arbitration**: Candidate code is patched and executed inside an isolated git worktree (`.ide/shadow_worktree`). Only when **100% of polymorphic probes (Static AST + Dynamic CLI tests)** PASS is the patch atomically merged into the working tree.

### 2. ⚡ EARNEST Core & OS (`earnest-core` / `earnest`)
The sovereign agentic execution engine:
- **MCP-Native (Model Context Protocol)**: Exposes 14+ standardized tools over stdio/HTTP (`earnest-ide-core --mcp --workspace <path>`), enabling any Frontier model (Claude, GPT, Gemini) to act as architect while delegating execution to local, specialized models.
- **ReAct Execution Engine**: Fast native loop with strict token accounting, tool registration persistence, and OS scheduler delegation (no rogue background daemons).
- **Zero-Build Vanilla UI**: Ultra-lightweight Web components + Monaco Editor powered by Tauri v2.

### 3. 🧠 EARNEST BCPE (`earnest-bcpe`)
The Experience-driven Knowledge Base:
- **Continuous Learning from Trials**: Stores incidents, failure modes, and successful probe templates into an embedded SQLite/RAG store.
- **Anti-Looping & Memory Recall**: During Mode 3 design, the agent queries (`kb_search`) previous real-world incidents to avoid reproducing known architectural mistakes.

---

## 🔄 The 4-Stage Governance Workflow

```mermaid
sequenceDiagram
    autonumber
    actor Architect as Human / Frontier Model
    participant IDE as Earnest IDE (Mode 3)
    participant Lock as Invariants Lock (SHA-256)
    participant Shadow as Shadow Worktree
    participant Workspace as Working Tree

    Architect->>IDE: Define Spec & Polymorphic Probes (AST + Tests)
    IDE->>IDE: Generate .ide/invariants.json
    Architect->>Lock: Approve & Seal (Calculates SHA-256, set_readonly 0444)
    Note over IDE,Lock: Transition to Mode 2 (Constrained)
    
    loop Implementation Trial
        IDE->>Shadow: Apply Candidate Patch in .ide/shadow_worktree
        Shadow->>Shadow: Run Static AST Inspection
        Shadow->>Shadow: Run Dynamic CLI Tests (cargo test, pytest...)
    end
    
    alt 100% Probes PASS
        Shadow->>Workspace: Atomic Merge to Real Workspace
        Workspace-->>Architect: Deliverable Verified & Audited
    else Any Probe FAILS
        Shadow-->>IDE: Reject Patch, Provide Trace, Working Tree Untouched
    end
```

---

## 🚀 Quick Start

### Prerequisites
- **Rust**: `1.80+` (edition 2021/2024, `cargo`)
- **Python**: `3.11+` (`pytest` for agent tests)
- **Git**: Installed and accessible in your `PATH`

### 1. Clone the repository
```bash
git clone https://github.com/lecyberbill/Earnest.git
cd Earnest
```

### 2. Validate Cockpit & Core Invariants
Prove that all 10 architectural invariants are strictly respected:
```bash
python tests/validate_invariants.py
```
```text
=== Validating 10 Architectural Invariants ===
[INV-01-SCHEMA-SQLITE] ... OK [PASS]
[INV-02-NO-DAEMON] ... OK [PASS]
[INV-03-CORE-TOOLS-SCHEMA] ... OK [PASS]
[INV-04-STORE-RECALL-MEMORY-ISOLATION] ... OK [PASS]
[INV-05-SANDBOX-EXECUTION] ... OK [PASS]
[INV-06-REGISTER-TOOL-PERSISTENCE] ... OK [PASS]
[INV-07-EXPLICIT-FAILURE] ... OK [PASS]
[INV-08-NO-UNAUTHORIZED-EXTERNAL-PROCESS] ... OK [PASS]
[INV-09-ZERO-BUILD-VANILLA-UI] ... OK [PASS]
[INV-10-OS-SCHEDULER-DELEGATION] ... OK [PASS]

ALL 10 INVARIANTS ARE 100% RESPECTED & COMPLIANT!
```

### 3. Run Unit Tests
```bash
pytest tests/
```

### 4. Build and Run EARNEST IDE Core (MCP Server)
```bash
cd earnest-ide/core
cargo run --release -- --mcp --workspace /path/to/project
```

### 5. Plug EARNEST into Claude Desktop / Antigravity / Any MCP Client
Add EARNEST to your MCP client configuration (`claude_desktop_config.json` or `mcp_config.json`):
```json
{
  "mcpServers": {
    "earnest-ide": {
      "command": "/path/to/Earnest/earnest-ide/core/target/release/earnest-ide-core.exe",
      "args": ["--mcp", "--workspace", "/path/to/your/project"]
    }
  }
}
```

---

## 📂 Repository Structure

```text
Earnest/
├── crates/                     # 30 modular Rust crates (earnest-pdf, earnest-svg, earnest-office, earnest-browser, earnest-db, earnest-subagent-bus, symbol-index, js-syntax-check, json-repair, atomic-patch, kv-wal-engine, agent-scheduler, chromatix-vault, tool-guard, shell-guard, log-sanitizer, loop-detector, context-trimmer, token-compactor, retry-budget, circuit-guard, tool-output-cache, stream-cleaner, react-resilience, dotenv-shield, glob-ignore, expr-eval, cron-pulse, lockfree-ring, web-reader)
├── docs/                       # Architecture specs, technical reports & Qwen 3.8 benchmarks
├── earnest-bcpe/               # Experience Knowledge Base (RAG, CLI & MCP server)
├── earnest-core/               # Rust Native Engine: ReAct loop, DAG pipelines, SSE streaming & HTTP server
├── earnest-ide/                # Governance IDE
│   ├── core/                   # Rust backend: MCP server, Shadow Worktree, Invariants, generic LSP
│   ├── src-tauri/              # Desktop wrapper (Tauri v2)
│   └── ui/                     # Vanilla ES Modules + Monaco Editor UI cockpit
├── earnest-wf-engine/          # Deterministic WFL Workflow Engine (wf-core, wf-mcp, wf-ui)
├── src-tauri/                  # Operation Center Desktop wrapper (Tauri v2)
├── ui/                         # Operation Center Cockpit (Vanilla Web Components + WFL Studio)
└── .ide/                       # Project-level governance policy & invariant definitions
```

### 🎛️ Operation Center (Cockpit) Highlights
- **Real-Time SSE Streaming & Cancel**: Live ReAct step/tool/final events over `GET /api/runs/{id}/stream` with immediate cooperative cancellation (`POST /api/runs/{id}/cancel`).
- **Dynamic Models & Context Window**: Auto-discovers loaded models from local/cloud providers (`/api/providers/models`), displays active context length, and honors `max_steps=0` (unlimited) with anti-loop protection.
- **Multi-Agent Pipeline, WFL Studio & Live Logs**: Orchestrates Architect → Dev → QA pipelines, includes a **Fortra Automate-style 3-pane Visual WFL Studio** (`workflow-studio.js` with 17 actions, `Then/Else` & `For Each` branches, bidirectional Visual ↔ YAML sync, `/api/workflows/detail|validate|save`), streams live structured logs in the **Logs** tab, and supports sandboxed HTML artifact preview.
- **Interactive Chat & Stream Cleaning**: Safe Markdown rendering (`stream-cleaner` separating `<thought>`/`<think>` blocks), animated assistant status, and **Read / Stop** voice synthesis toggle.
- **IDE Governance & Safety**: Polyglot `project-integrity-gate` (`cargo test` + `cargo clippy -D warnings` for Rust) before Shadow Worktree merge, sandbox iteration tools (`shadow_check`, `shadow_copy`, `shadow_validate_and_merge`, shadow-aware `read_file`), flat `add_invariant` schema for local models, `loop-detector` (exact-repeat, stagnation & alternation-cycle detection), per-run Git **Time-Travel** checkpoints (`/api/ide/checkpoint/restore`), live **Logs IDE** tab, `symbol_search` + `workspace_map` (`symbol-index`), `atomic-patch` (LCS diff + indentation-tolerant `apply_patch`), automatic secret redaction (`log-sanitizer`), configurable Ollama `num_ctx` (`EARNEST_OLLAMA_NUM_CTX`), and a generic **JSON-RPC 2.0 LSP client** with live diagnostics (`setModelMarkers`) and a 12-language auto-install catalog (`/api/ide/lsp/*`).
- **BCPE MCP Protocol (`earnest-bcpe`)**: Integrated across both `earnest-ide` and `earnest-core` (`kb_list_products`, `kb_search`, `kb_propose` with unified `resolve_kb_db_path()`), plus manual product creation, filtering, and entry deletion in the Experience Base UI (`/api/ide/kb/*`).

---

## 🧰 Complete Feature Suite (Core, Crates, IDE, BCPE & WFL)

### 1. Earnest Core & Desktop (`earnest-core`, `src-tauri`, `ui/`)
- **ReAct Execution Harness**: Multi-provider `LLMRouter` with automatic fallback, SQLite run checkpoints (`run_checkpoints`), `paranoid_mode` (blocks disk/terminal mutations), `goal_mode` (Goal Gate + test Stop-Hook + deterministic **`RunReceipt`** proof block), and Whisper voice input (`whisper-helper.js`).
- **30 Native Agent Tools**:
  - **Code & Surgical Navigation**: `read_file`, `read_symbol` (line-bounded snippet via `symbol-index`), `symbol_search`, `workspace_map`, `list_dir`, `grep_search`, `check_js_syntax`, `edit_file` (with automatic **post-edit syntax/compiler check** for `.js`/`.html`/`.json`/`.py`/`.rs` and pre-edit **file snapshot**).
  - **Git & Test Verification**: `git_status`, `git_diff`, `git_rollback`, `restore_snapshot` (works on untracked files too), and `verify_tests` (structured `passed` verdict + **`diff_integrity_guard`** against test weakening/`#[ignore]`/`.skip`).
  - **Zero-Python Document & Vector Generation**: `create_pdf` (PDF 1.4 A4, WinAnsi, exact `xref`, clickable `/URI` links, `include_toc`, JPEG `/DCTDecode`), `create_svg` (10 modes: `bar`, `line`, `pie`, `donut`, `gauge`, `scatter`, `diagram` with Bézier routing, plus the fully auto-adaptive infographics `timeline`, `kpi_grid` and `layers`), `create_docx`, `create_xlsx`, `create_pptx`, `create_artifact`.
  - **Web, Memory, Terminal & Email**: `web_search`, `web_fetch`, `terminal_exec`, `store_memory` / `recall_memory` (including automatic episodic fix-memory on error-to-pass transitions), `list_skills` / `read_skill`, `send_email` (SMTP + `chromatix-vault`), BCPE bridge (`kb_list_products`, `kb_search`, `kb_propose`), and dynamic MCP client.
- **Native Artifact Previews (`ui/`)**: Centered dark-mode SVG vector preview and inline native PDF `<iframe>` viewer powered by `/api/artifacts/raw`.

### 2. Modular Rust Crates (`crates/` — 30 Crates)
- **Native Document & Vector Generation**: `earnest-pdf` (zero-dep, `#![forbid(unsafe_code)]`), `earnest-svg` (zero-dep, `#![forbid(unsafe_code)]` — see [Auto-Adaptive SVG Layout](#5-earnest-svg-auto-adaptive-layout-engine) below), `earnest-office` (`.docx`/`.xlsx`/`.pptx` OpenXML).
- **Code Analysis & Patching**: `symbol-index` (zero-dep multi-language indexer), `js-syntax-check`, `atomic-patch`, `glob-ignore`.
- **LLM Resilience & Context Engineering**: `json-repair`, `stream-cleaner`, `context-trimmer`, `token-compactor`, `loop-detector`, `retry-budget`, `circuit-guard`, `react-resilience`, `tool-output-cache`.
- **Security & Secret Hygiene**: `tool-guard`, `shell-guard`, `log-sanitizer`, `dotenv-shield`, `chromatix-vault`.
- **Infrastructure & Scheduling**: `kv-wal-engine`, `lockfree-ring`, `agent-scheduler`, `cron-pulse`, `expr-eval`, `web-reader`.

### 3. Earnest IDE & Governance (`earnest-ide/`, `earnest-governance-kit/`)
- **3-Mode Governance**: `Normal`, `Architecture` (design & contracts), and `Constrained` (Mode 2 locked via SHA-256 `.ide/invariants.lock`).
- **Shadow Worktree (`.ide/shadow_worktree`)**: Isolated staging, polymorphic probe execution (`cargo_test`, `cargo_clippy`, `pytest`, `node --test`, `project-integrity-gate`), and atomic `merge_to_workspace` (safely skipping `.ide/` governance artifacts).
- **MCP Governance Server (`earnest_gov_mcp`)**: Exposes `gov_status`, `gov_add_invariant`, `gov_seal_architecture`, `gov_write_code`, `gov_shadow_check`, `gov_shadow_validate_and_merge`.
- **IDE Capabilities**: Generic JSON-RPC 2.0 LSP client (12-language catalog + live diagnostics), PTY terminal, Git integration with secret-leak guard, Monaco Editor UI, programmable lifecycle hooks (`.ide/hooks.json` via `register_hook` / `list_hooks` / `remove_hook` on `pre_run`, `post_write_code`, `on_run_complete`), and custom user-invokable slash commands (`/mafonction` stored in `.ide/commands.json` via `register_slash_command` / `list_slash_commands` / `remove_slash_command`, plus `/commands` & `/help`).

### 4. Earnest BCPE (`earnest-bcpe/`) & Workflow Engine (`earnest-wf-engine/`)
- **BCPE Experience KB (MCP + SQLite `kb.db`)**: 11 MCP tools (`kb_list_products`, `kb_create_product`, `kb_search`, `kb_get`, `kb_check`, `kb_report_incident`, `kb_propose`, `kb_record_outcome`, `kb_confirm`, `kb_attach_repro`, `kb_retract`) with optimistic versioning, review queue, and `kb_stats`.
- **Deterministic WFL Engine (`earnest-wf-engine/`)**: Grammar validation (`wfl_get_grammar`, `wfl_validate`), draft/seal lifecycle (`wfl_save_draft`, `wfl_seal`), execution & inspection (`wfl_run`, `wfl_inspect_run`, `wfl_list_runs`), cron scheduling (`wfl_set_cron`), and folder/state management (`wfl_set_folder`, `wfl_set_enabled`).

### 5. `earnest-svg` Auto-Adaptive Layout Engine

`earnest-svg` renders diagrams from a **purely semantic** spec (`LayersSpec`, `LayerBand`, `LayerItem`, `ChartSpec`, `TimelineSpec`, `KpiGridSpec`, `DiagramSpec`, …). The caller — typically a small local LLM — supplies **only text, badges and descriptions**. It never computes coordinates, column counts, card widths or heights: every geometric decision is taken internally by deterministic Rust, in pure `std` with **zero external dependency** and `#![forbid(unsafe_code)]`.

| Internal mechanism (`src/layout.rs` + `src/infographic.rs`) | Behaviour |
|---|---|
| `estimate_text_width(text, font_size, bold)` | Conservative sans-serif metric (0.54 regular / 0.60 bold ratio + 2 px safety margin) so text is **never** underestimated. |
| `wrap_text(text, max_width, …)` | Word-boundary wrapping; a single over-long word is kept whole rather than truncated. |
| **Band flex-wrap** | Target canvas 1200 px with `MIN_CARD_W = 260` — calibrated on the longest workspace crate name (`earnest-subagent-bus`, ~206 px bold, leaves 18 px slack). A band exceeding the per-row capacity is split into **balanced sub-rows** (e.g. 11 items → 3+3+3+2, 6 items → 3+3). |
| **Title / badge anti-collision** | Compares `title_width + badge_width + gap` against the card's usable width; when space is insufficient the badge drops onto its own line beneath the title instead of being superimposed. |
| **Bottom-up height computation** | Each card measures its real height (title lines + badge + wrapped body), each row aligns on its tallest card, then band heights and the final `<svg>` `viewBox` are derived. |

**Geometry probe (`tests/layers_geometry.rs`)**: a dense 30-crate matrix — bands of 6, 5, 4, 4 and 11 items supplied with semantics only — is rendered then parsed back to assert mathematically that **(a)** no text overflows its card bounds, **(b)** no badge overlaps a title, **(c)** no card overlaps another card or escapes its band.

```bash
cd crates/earnest-svg
cargo test --all-targets     # 10 tests, geometry probe included
cargo clippy --all-targets -- -D warnings
```

Reference output: [`docs/earnest_crates_layers.svg`](docs/earnest_crates_layers.svg) — `viewBox="0 0 1200 1738"`, 102 rects, 105 text nodes, 30 crates, generated by [`crates/earnest-svg/examples/crates_layers.rs`](crates/earnest-svg/examples/crates_layers.rs).

---

## 🔒 Security & Verification Guarantees

- **Tamper-Proof Invariants**: Changes to `.ide/invariants.json` invalidate the SHA-256 seal stored in `.ide/invariants.lock`, immediately halting write permissions until re-approved.
- **Zero-Pollution Sandbox**: The main working tree is never touched during trial cycles; build artifacts and failures remain isolated in detached worktrees.
- **Local Sovereignty**: Sensitive credentials and keys use local OS-level encryption (Windows DPAPI / local secrets). No proprietary vendor lock-in.

---

---

## 🏆 Showcase: `kv-wal-engine` Built Under Strict Governance

To stress-test Earnest IDE from scratch, we tasked **Earnest Copilote** with building a **crash-safe transactional Key-Value engine in pure Rust** (`kv-wal-engine`, zero external dependencies) under intentionally tight resource constraints (36k-char context compaction and 30-step ReAct checkpoints, forcing the agent to rely on `.ide/invariants.json` and disk truth across runs):

- **Base Prompt**:
  > *"Build a transactional key-value storage engine in Rust (`kv-wal-engine`) with a binary CRC32 WAL + `fsync`, ACID transactions with Snapshot Isolation (MVCC + `WriteConflict`), atomic compaction (`.tmp` + `rename` + WAL truncation), and crash-recovery tests."*
- **Mode 3 → Mode 2 Flow**:
  1. **Mode 3 (`architecture`)**: Earnest Copilote designed 5 modules (`wal.rs`, `engine.rs`, `mvcc.rs`, `snapshot.rs`, `lib.rs`) and sealed **10 contracts (`C1`–`C10`)** in `.ide/invariants.json` + `.ide/invariants.lock` (SHA-256).
  2. **Mode 2 (`constrained`)**: Every patch was compiled and verified inside `.ide/shadow_worktree/` before promotion to the workspace.
- **Verified Results**:
  - **`cargo test --all-targets`**: **23/23 tests passing** (`wal_format`, `crash_recovery` at every byte offset, `mvcc_conflict`, `compaction_restart`).
  - **`cargo clippy --all-targets -- -D warnings`**: **0 warnings, 0 errors**.
  - **E2E Functional Stress Test**: `1,301` durable WAL ops with `fsync` in **430 ms**, simulated crash + atomic snapshot compaction in **21 ms**, 100% data verified after full restart.
  - **Dogfooding**: `kv-wal-engine` is now integrated into `earnest-ide-core` (`/api/ide/kv_state`) for crash-safe IDE state persistence.

---

## 📄 License

Dual-licensed under either of:
- [Apache License, Version 2.0](LICENSE-APACHE)
- [MIT License](LICENSE-MIT)

at your option.


## Benchmarks, Stress-Tests & Reports (`docs/`)

### Governed Rust Crates & Engines
- [`kv-wal-engine`](docs/STRESS_TEST_KV_WAL_ENGINE.md) — Crash-safe CRC32 WAL + MVCC Snapshot Isolation + atomic compaction
- [`json-repair`](docs/BENCHMARK_JSON_REPAIR.md) — Surgical RFC 8259 JSON repair for truncated LLM payloads
- [`loop-detector`](docs/BENCHMARK_LOOP_DETECTOR.md) — Exact-repeat, stagnation & alternation-cycle detection
- [`tool-guard`](docs/BENCHMARK_TOOL_GUARD.md) — Tool-call validation & safety guardrails
- [`token-compactor`](docs/BENCHMARK_TOKEN_COMPACTOR.md) — History & prompt token compaction
- [`agent-scheduler`](docs/BENCHMARK_AGENT_SCHEDULER.md) — Multi-agent DAG task scheduler
- [`context-trimmer`](docs/BENCHMARK_QWEN38_CONTEXT_TRIMMER.md) — Bounded tool-output truncation & history trimming
- [`tool-output-cache`](docs/BENCHMARK_QWEN38_TOOL_OUTPUT_CACHE.md) — Zero-dependency LRU cache with path invalidation
- [`retry-budget`](docs/BENCHMARK_QWEN38_RETRY_BUDGET.md) — Sliding-window retry budget & circuit-breaker
- [`stream-cleaner`](docs/BENCHMARK_QWEN38_STREAM_CLEANER.md) — Streaming `<thought>` / `<think>` tag separator state machine

### Model & Autonomous Run Benchmarks
- [`earnest-core` MCP Autonomous Run](docs/BENCHMARK_EARNEST_CORE_MCP_AUTONOMOUS.md) — End-to-end MCP autonomous execution benchmark
- [LFM-3 Patch Guard](docs/BENCHMARK_LFM3_PATCH_GUARD.md) — Local LFM-3 patch & governance evaluation
- [Python Rate Limiter](docs/BENCHMARK_PYTHON_RATE_LIMITER.md) — Local model benchmark on Python rate limiting
- [TransRust Flux3 Stress-Test](docs/STRESS_TEST_TRANSRUST_FLUX3.md) — Complex multi-module Rust stress-test

### Architecture & Specs
- [Technical Report](docs/TECHNICAL_REPORT.md) · [Test & E2E Run Log](docs/TEST_AND_E2E_LOG.md) · [Architecture Spec](docs/spe.md) · [Atlas](ATLAS.md)

---

## ⚙️ Configuration, `EARNEST.md` & Skills (3-Mode Philosophy)

### 1. `EARNEST.md` (Global & Project)
- **Global**: `%APPDATA%\Earnest\EARNEST.md` (Windows) or `~/.earnest/EARNEST.md` (Linux/macOS), overridable via `EARNEST_HOME`.
- **Project**: `EARNEST.md` at the project root (or `.earnest/EARNEST.md`).
- **`earnest-core` (Desktop / CLI)**: always injected at run startup (project-level complements global-level).
- **`earnest-ide` (3-Mode Governance)**:
  - **Mode 1 (`Normal`)**: `EARNEST.md` (global + project) **is loaded** — users work freely with their own rules.
  - **Mode 2 (`Constrained`) & Mode 3 (`Architecture`)**: `EARNEST.md` **is intentionally not loaded**, preserving strict cryptographic invariant governance (`.ide/invariants.json`), `policy.json`, and `shadow_worktree` without interference.

### 2. Skills (`list_skills` / `read_skill`)
- The WFL skill ([`earnest-wfl`](.gemini/skills/earnest-wfl/SKILL.md)) is natively embedded in `earnest-core`.
- Additional skills can be placed in `.gemini/skills/<name>/SKILL.md` or `.earnest/skills/<name>/SKILL.md` without affecting `.ide/` governance.
