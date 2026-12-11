# Draft — Hugging Face Post: Earnest Suite

> **Note**: Brouillon à adapter avant publication (capture d'écran / lien repo / release `.zip` ou installeur).

---

## Title Ideas
- **Earnest: A ~79 MB Pure-Rust Agentic IDE & Governance Suite Built for Local LLMs (Ollama 128K, Shadow Worktrees, BCPE)**
- **Building a Reliable Agentic Coding Studio in Pure Rust (~79 MB): Earnest IDE + Invariant Governance + Experience Base**

---

## Post Body (English — ready for Hugging Face)

Over the last few months (330+ commits), we have been building **Earnest**, a local-first agentic IDE and multi-agent control suite written in **Rust** (`WebView2` / Tauri — **~79 MB total** across all 5 release binaries, with zero Electron/Node runtime overhead).

Our goal was simple: make local open-weights models (like **Qwen4 35B-A3B** on **Ollama** with a **131K context window**) genuinely reliable on real-world engineering tasks — not just toy demos.

### What’s inside the ~79 MB Suite
1. **Earnest IDE Pro** (`earnest-ide-desktop.exe`, 36 MB):
   - Monaco editor + `Ctrl+K` inline AI edit + unified Diff viewer + multi-PTY terminals
   - Multi-stack Project Manager (Rust, Node.js, Python, etc.)
   - Scroll-up virtualized/SQLite-backed conversation history with automatic 90-day retention pruning
2. **3-Mode Governance & Shadow Worktrees**:
   - **Mode 1 (Normal)**: fast autonomous iteration
   - **Mode 2 (Constrained)**: edits isolated in a Git shadow worktree, verified by `shadow_check` (build/test probes) before merging (`shadow_validate_and_merge`), plus `shell_guard` & `atomic_patch`
   - **Mode 3 (Architect)**: dual-head architecture framing & contract sealing (`ask_architect` escalation)
3. **BCPE — Experience Base** (`kb.exe`, 6 MB):
   - Local SQLite knowledge base with a single-owner MPSC queue + HTTP/MCP server
   - Captures real debugging discoveries (`kb_propose`) and verified fixes so agents don’t repeat the same multi-minute mistakes across runs (tested recently on real Adobe InDesign ExtendScript COM automation!)
4. **Chromatix Vault & 29 Specialized Rust Crates**:
   - Encrypted `.vault.png` secret storage (`chromatix-vault`)
   - Guardrails & reliability crates (`earnest-db`, `kv-wal-engine`, `loop-detector`, `circuit-guard`, `tool-guard`, `token-compactor`, `stream-cleaner`, `json-repair`, `earnest-browser` CDP, `earnest-office`, `earnest-pdf`, `earnest-svg`)
5. **Earnest Agent Cockpit & WFL Workflow Engine** (`earnest-desktop.exe`, `wf-mcp.exe`, `earnest_gov_mcp.exe`):
   - Standalone agent control tower + deterministic WFL workflow engine + ready-to-use MCP servers.

### Why Local LLMs + Governance Works
Instead of trusting an LLM blindly, Earnest forces empirical verification (build/test probes in shadow worktrees, real COM/CLI execution) and feeds verified discoveries back into BCPE. Even a 35B-class local MoE model running on a single 32 GB GPU (~21 GB VRAM at 131K context) can ship complex, verified fixes end-to-end.

---
*Looking for feedback from builders running local models on Ollama / llama.cpp / DeepSeek — installer & source details coming soon!*
