# EARNEST Suite — Complete User Guide & Wiki

> **E**xperience-driven **A**gentic **R**untime & **N**ested **E**ngineering with **S**ealed **T**ruths

This guide covers the complete **EARNEST** ecosystem: **Earnest IDE Pro**, **Earnest Operation Center**, **EARNEST BCPE** (Experience Knowledge Base), **Earnest Workflow Engine (WFL)**, and the **Portable Governance Kit**.

---

## Table of Contents

1. [Suite Architecture](#1-suite-architecture)
2. [Installation & Launching](#2-installation--launching)
3. [Earnest IDE Pro — User Guide](#3-earnest-ide-pro--user-guide)
   - [3.1 Workspace, Editor, LSP & Terminal](#31-workspace-editor-lsp--terminal)
   - [3.2 LLM Providers & Dual-Head Configuration](#32-llm-providers--dual-head-configuration)
   - [3.3 The 3 Governance Modes](#33-the-3-governance-modes)
   - [3.4 Multimodal Vision Input (`Ctrl+V`, Drag & Drop, `📎`)](#34-multimodal-vision-input-ctrlv-drag--drop-)
   - [3.5 Live Web Preview (`🌐 Preview`)](#35-live-web-preview--preview)
   - [3.6 Run Observability, Model Tracking & Markdown Export](#36-run-observability-model-tracking--markdown-export)
4. [Earnest Operation Center (`earnest-desktop`)](#4-earnest-operation-center-earnest-desktop)
5. [EARNEST BCPE — Experience Knowledge Base](#5-earnest-bcpe--experience-knowledge-base)
6. [Earnest Workflow Engine (WFL)](#6-earnest-workflow-engine-wfl)
7. [Portable Governance Kit (External IDEs & CLIs)](#7-portable-governance-kit-external-ides--clis)
8. [Data Storage, Guardrails & Troubleshooting](#8-data-storage-guardrails--troubleshooting)

---

## 1. Suite Architecture

```mermaid
flowchart LR
    IDE["Earnest IDE Pro (Tauri / :8090)"] <-->|"MCP / HTTP"| CORE["Earnest Operation Center (Tauri / :8080)"]
    IDE <-->|"kb.db / MCP"| BCPE["EARNEST BCPE (Experience KB)"]
    CORE <-->|"kb.db / MCP"| BCPE
    IDE <-->|"WFL / MCP"| WFL["Workflow Engine (earnest-wfl)"]
    CORE <-->|"WFL / MCP"| WFL
    EXT["Claude Code / Cursor / Windsurf / Antigravity"] <-->|"earnest_gov_mcp + kb"| IDE
```

| Component | Purpose | Default Port / Transport |
|---|---|---|
| **Earnest IDE Pro** (`earnest-ide-desktop` / `earnest-ide-core`) | Spec-first coding IDE, Monaco editor, LSP, PTY, Dual-Head ReAct Copilot, Shadow Worktree governance | `127.0.0.1:8090` (HTTP) / stdio (`--mcp`) |
| **Earnest Operation Center** (`earnest-desktop` / `earnest-core`) | Autonomous ReAct agent OS, Goal Mode, headless Edge/Chrome CDP + Vision, Office/PDF/SVG tools, scheduler | `127.0.0.1:8080` (HTTP) / stdio (`--mcp`) |
| **EARNEST BCPE** (`kb`) | Persistent engineering memory (pitfalls, rules, verified fixes, incident tracking) | stdio (`kb mcp` / `kb serve`) |
| **Workflow Engine** (`wf-mcp`) | Declarative DAG workflows (`WFL`), validation, sealing, cron execution | stdio (`wf-mcp`) |
| **Portable Governance Kit** (`earnest_gov_mcp`) | Brings Mode 3 → SHA-256 Seal → Mode 2 Shadow Worktree to any MCP-compatible client | stdio (`earnest_gov_mcp`) |

---

## 2. Installation & Launching

### Build from Source (Rust + Cargo)

```powershell
# Earnest IDE Pro (Desktop + Core)
cargo test --manifest-path earnest-ide/core/Cargo.toml
cargo build --release --manifest-path earnest-ide/src-tauri/Cargo.toml

# Earnest Operation Center (Desktop + Core)
cargo build --release --manifest-path src-tauri/Cargo.toml

# Portable Governance & BCPE Kit (Windows)
.\earnest-governance-kit\install.ps1
```

### Launching Desktop Apps or Headless Web Servers

- **Earnest IDE Pro (Desktop)**: run `earnest-ide/src-tauri/target/release/earnest-ide-desktop.exe`
- **Earnest IDE Pro (Web / Headless)**:
  ```bash
  earnest-ide-core --host 127.0.0.1 --port 8090 --workspace /path/to/project
  ```
- **Earnest Operation Center (Desktop)**: run `src-tauri/target/release/earnest-desktop.exe`
- **Earnest Operation Center (Web / Headless)**:
  ```bash
  earnest-core --serve --host 127.0.0.1 --port 8080
  ```

---

## 3. Earnest IDE Pro — User Guide

### 3.1 Workspace, Editor, LSP & Terminal

- **Project Switcher & File Tree**: Open any local folder (Git-initialized repositories are recommended for Shadow Worktree isolation in Mode 2).
- **Monaco Editor**: Full syntax highlighting, diagnostics, hover, go-to-definition, and signature help via integrated LSP servers.
- **Integrated PTY Terminal**: Real interactive shell inside the IDE (`Ctrl+C`, `Ctrl+V`, resize, restart).
- **`@` File Mentions**: Type `@` in the Copilot prompt box (`#agent-prompt`) to autocomplete and attach up to 12 KB of any project file directly into your instruction.

### 3.2 LLM Providers & Dual-Head Configuration

Open **Preferences → Models** to configure providers:
- **Cloud Providers (OpenAI-compatible)**: e.g., DeepSeek Cloud (`https://api.deepseek.com`, `deepseek-flash`).
- **Local Providers (Ollama / LM Studio)**: e.g., `http://192.168.1.165:11434` with `qwen3.8:27b`, `inkling-2-mini:latest`, `gemma4:31b`, etc.
  - **Dynamic `num_ctx` Auto-Backoff**: If an Ollama host returns an OOM error (`500`/`503`), Earnest automatically steps down `num_ctx` (`65536` → `32768` → `16384` → `8192`) and caches the safe context window per `(base_url, model)`.
- **Disabled Provider Guard**: Providers toggled off (`is_enabled = 0`) appear grayed out with `(désactivé)` in the chat and Dual-Head selectors so they cannot be accidentally selected.

#### Setting Up Dual-Head (Architect + Local Worker)
Click **LLM Choose** in the chat toolbar to pair:
1. **Architect Model** (e.g., `DeepSeek Cloud` — handles framing, invariant design, and end-of-run supervision).
2. **Realization / Worker Model** (e.g., `qwen3.8:27b` or `inkling-2-mini:latest` — executes code changes locally).
3. Optional toggles (enabled when Architect ≠ Worker):
   - **Extended Autonomy**: Allows the Architect to approve up to 2 technical invariant adjustments per Mode 2 run while keeping functional changes gated by HITL.
   - **Mode 1: Bicéphale Autonome (Vibe → Délégation)**: Interactive framing on the Architect followed by supervised autonomous execution on the local Worker without SHA-256 sealing.

### 3.3 The 3 Governance Modes

#### Mode 1 — Normal & Mode 1 Dual-Head Autonomous
- **Normal**: Standard coding copilot with full tool access.
- **Mode 1 Dual-Head**:
  1. **Phase 1 (Framing)**: Discuss requirements freely with the Architect.
  2. Click **🚀 Déléguer** (or let the Architect call `delegate_to_worker`) and confirm the brief, target files, and verification command in the HITL modal.
  3. **Phase 2 (Execution)**: The local Worker implements and verifies the brief autonomously while the Architect supervises end-of-run quality (`CONTINUE` / `DELIVERED`).
  4. Use **🏛️ Architecte** at any time during execution to escalate to the Architect immediately.

#### Mode 3 — Architecture (Spec-First)
- **Strict Read-Only on Code**: Direct code writes are blocked.
- The Architect inspects the codebase, queries BCPE (`kb_search`), and defines verifiable contracts (unit/integration tests or static checks) in `.ide/invariants.json` via `add_invariant`.
- Click **Approve & Seal Architecture** (or `seal_architecture`) to hash `.ide/invariants.json` into a read-only (`0444`) `.ide/invariants.lock` (SHA-256) and transition to **Mode 2**.

#### Mode 2 — Constrained (Shadow Worktree Arbitration)
- All code mutations are staged inside an isolated git worktree (`.ide/shadow_worktree`) via `write_code` (`stage_only: true` supported for multi-file atomic changes).
- Run tests/linters inside the shadow worktree via `shadow_check`.
- `shadow_validate_and_merge` runs **100% of sealed probes** plus the `project-integrity-gate` (checks for skipped/weakened tests or hardcoded bypasses) before atomically merging into your real workspace.
- **Checkpoints & Rollback**: Type `/recall` in the chat input to restore the latest `earnest-checkpoint-latest` git checkpoint.

### 3.4 Multimodal Vision Input (`Ctrl+V`, Drag & Drop, `📎`)

You can attach up to **4 images** (`PNG`, `JPEG`, `GIF`, `WebP`) to any Copilot prompt:
- **Paste (`Ctrl+V`)** a screenshot directly into `#agent-prompt`.
- **Drag & Drop** image files onto the prompt box.
- **Click `📎`** to pick image files from disk.

Thumbnails appear above the prompt box with a `×` remove button and are rendered inside your chat bubble.
- **DeepSeek Cloud**: Images are automatically uploaded via `POST /files` (`purpose=user_data`, 24-hour `expires_after` TTL, cached in-memory by SHA-256 so multi-step ReAct loops never re-upload the same screenshot) and referenced via `{"type": "file", "file": {"file_id": "..."}}`.
- **Ollama Vision (`gemma4:31b`, `inkling-2-mini`, `gemma3`) & OpenAI Vision**: Sent natively via `images` / `image_url`.

### 3.5 Live Web Preview (`🌐 Preview`)

Click **🌐 Preview** in the chat toolbar to launch and test web apps (such as Node.js or Python servers) directly inside Earnest IDE:
- Auto-detects `src/server.js`, `server.js`, `package.json` (`scripts.start`), or `public/index.html` / `index.html`.
- Binds to a free local port (`PORT` injected automatically) and opens an embedded modal (`#ide-preview-modal`) with:
  - Live `<iframe>` preview
  - **🔄 Recharger** (reload frame)
  - **↗ Ouvrir** (open in external browser)
  - **⏹️ Stop & Fermer** (terminates the background server process cleanly)

### 3.6 Run Observability, Model Tracking & Markdown Export

- **Live Model Badge**: During execution, `.run-model-badge` in the assistant bubble and `#status-active-model` in the status bar show the actual backend serving each step.
- **Database Accounting**: `runs.model` in `data.db` records the real `backend_used` alongside `duration_ms` and `total_tokens` (split between local `0 €` tokens and cloud tokens).
- **1-Click Markdown Export**: Every completed run includes a **📋 Copier résumé** button that copies a formatted Markdown summary (Run ID, workspace, real model, duration/tokens, prompt, and answer) ready to paste into `docs/TEST_AND_E2E_LOG.md`.

---

## 4. Earnest Operation Center (`earnest-desktop`)

Designed for general-purpose autonomous tasks beyond code editing:
- **Goal Mode**: Structured execution with live progress checklists (`update_plan`) and interactive clarification prompts (`ask_user`).
- **Browser CDP & Vision (`crates/earnest-browser`)**: Headless Edge/Chrome automation (`browser_open`, `browser_wait`, `browser_scroll`, `browser_eval`, `browser_screenshot`, `browser_close`) paired with `read_image` for visual inspection.
- **Document & Media Tools**: Create/read PDF (`earnest-pdf`), SVG (`earnest-svg`), Word/Excel (`earnest-office`), and evaluate math (`eval_expr`).
- **Scheduled Tasks & Voice**: Cron-based background runs and Whisper voice input (`ui/js/whisper-helper.js`).

---

## 5. EARNEST BCPE — Experience Knowledge Base

`earnest-bcpe` (`kb`) prevents agents from repeating solved mistakes:
- **Browse & Edit in IDE**: Open the **Knowledge Base (KB)** tab (`kb-view.js`) to inspect products, pitfalls, rules, and verified solutions.
- **MCP Tools**:
  - Query before coding: `kb_list_products`, `kb_search`, `kb_get`, `kb_check`
  - Record lessons learned: `kb_propose`, `kb_report_incident`, `kb_confirm`, `kb_attach_repro`, `kb_record_outcome`, `kb_retract`

---

## 6. Earnest Workflow Engine (WFL)

`earnest-wf-engine` (`earnest-wfl`) orchestrates repeatable multi-step DAG pipelines:
- **Author & Validate**: `wfl_get_grammar`, `wfl_validate`, `wfl_save_draft`, `wfl_seal`
- **Execute & Schedule**: `wfl_run`, `wfl_inspect_run`, `wfl_list_workflows`, `wfl_set_enabled`, `wfl_set_folder`, `wfl_set_cron`, `wfl_list_runs`

---

## 7. Portable Governance Kit (External IDEs & CLIs)

Bring Earnest's **Mode 3 → SHA-256 Lock → Mode 2 Shadow Worktree** and **BCPE** to **Claude Code**, **Cursor**, **Windsurf**, **Codex CLI**, or **Antigravity**:

1. Run `.\earnest-governance-kit\install.ps1` (installs `earnest_gov_mcp.exe` and `kb.exe` to `%LOCALAPPDATA%\Earnest\bin`).
2. Copy `earnest-governance-kit/mcp.example.json` and `earnest-governance-kit/AGENTS.md` into your project (or register globally via `claude mcp add`).
3. Use `gov_status`, `gov_add_invariant`, `gov_seal_architecture`, `gov_write_code`, `gov_shadow_check`, and `gov_shadow_validate_and_merge`.

---

## 8. Data Storage, Guardrails & Troubleshooting

- **IDE SQLite Database**: `%USERPROFILE%\.local\share\agent-manager\data.db` (stores `runs`, `run_traces`, `model_providers`, `app_settings`, `memories`, `projects`).
- **Per-Project Governance Artifacts**: `<project>\.ide\` (`policy.json`, `invariants.json`, `invariants.lock`, `audit.log`, `shadow_worktree\`).
- **Built-in Guardrails**:
  - **Shell Guard**: Intercepts risky shell commands for HITL approval (`/api/ide/shell_guard/allow`).
  - **Secret-Leak Guard**: `git_commit` blocks accidental plaintext secret commits.
  - **Anti-Clobber & Truncation Repair**: Rejects partial LLM-truncated `write_code` payloads (`finish_reason == "length"`) and fragment overwrites.
- **Common Troubleshooting**:
  - *Dual-Head didn't switch to local model*: Check **Preferences → Models** to verify the target provider is **enabled** (`is_enabled = 1`); disabled providers are marked `(désactivé)` in selectors and skipped by `sync_dual_head_active_model`.
  - *Ollama 500 OOM*: Earnest automatically steps down `num_ctx` and caches the safe limit per `(base_url, model)`.
  - *Preview fails to start*: Ensure the workspace contains `src/server.js`, `server.js`, `package.json` with `scripts.start`, or `index.html`.
