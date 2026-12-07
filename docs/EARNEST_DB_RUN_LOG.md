# EarnestDB — Architecture & E2E Run Log (SQLite Replacement)

> **Goal**: Build **`earnest-db`**, an embedded hybrid **Document + Graph + FTS (trigrams/BM25) + Vector (`f32` cosine)** database inspired by SurrealDB, backed by the crash-safe [`crates/kv-wal-engine`](../crates/kv-wal-engine) (`#![forbid(unsafe_code)]`, zero external dependencies), generated and verified under **Mode 3 → Mode 2 Dual-Head** (`deepseek_cloud` + `qwen4:35b-a3b`).

---

## 1. Context & Why Replace SQLite
- **Pain points with SQLite**:
  - Multi-thread / multi-process locking errors on Windows (`SQLITE_BUSY` / `os error 5`).
  - Rigid relational tables for BCPE knowledge graph relations (`incident -> caused_by -> entry -> fixed_by -> commit`).
  - Artificial split between relational tables, FTS5 virtual tables (`entries_fts_tri`, `memories_fts`), and vector storage (`memory_embeddings`).
- **Existing Foundation Reused**:
  - `crates/kv-wal-engine`: `CRC32`-framed WAL, `WalWriter`, `recover` / `replay_bytes`, `Snapshot`, `MvccStore`, `Engine`, and `Transaction`.

---

## 2. Mode 3 Architectural Framing (Architect)
- **Target Workspace**: `D:\Projet\earnest-db` (to be integrated into `crates/earnest-db` once green).
- **Status**: Mode 3 framing complete (`16` contracts **`C1..C16`**), ready to seal into Mode 2 Constrained.
- **Key Architectural Discovery**: `kv_wal_engine::Engine` does not expose public prefix/key iteration (`scan_prefix`), so `earnest-db` maintains explicit **catalogue & index keys** (`meta:tables`, `meta:cat:<table>`, `edge_out:`/`edge_in:` adjacency lists, FTS/vector index entries) inside the transactional KV store, with concurrency coordinated via `RwLock<Inner>`.
- **Target Layout**: `Cargo.toml` (only `kv-wal-engine`), `src/{lib,value,doc,graph,search,db,server}.rs` (`#![forbid(unsafe_code)]`), `tests/integration.rs`.
- **Invariants SHA-256 Hash**: `0f1e099c38ef4ad28856b81062e6ed23f47a43b92dccb63956ce80f42aa715c1`.

---

## 3. Mode 2 Execution Log (Worker `qwen4:35b-a3b` + Supervisor `deepseek-flash`)
- **Primary Build Run (`run_9242a98787d2`)**:
  - **Metrics**: `998,762 ms` (~16.6 min) · `3,398,683` tokens (`qwen4:35b-a3b`) + 3 Dual-Head `deepseek-flash` supervisor turns.
  - **Outcome**: Delivered all 7 core source files (`src/{lib,value,doc,graph,search,db,server}.rs`) and `Cargo.toml`, passing `5/5` unit tests and `clippy -D warnings`.
  - **Friction observed**: `src/lib.rs` declared `pub mod db/search/server` before those files were staged, triggering `E0583` (`file not found`) during intermediate `cargo_test` probes (`C6-P1`) until staging completed.
- **Final Integration & Verification Pass (`C15`)**:
  - **Metrics**: `99,311 ms` (~1.6 min) · **`387,208` local tokens (`0 €`)** · **`2,594` cloud tokens** (`deepseek-flash` → `DELIVERED`).
  - **Real Bug Caught & Fixed**: Worker detected that `db.insert` indexed documents into `FtsIndex` in-session while `VecIndex` was only populated at `open()`; updated `src/db.rs` (`insert` & `delete`) to maintain `VecIndex` in-session as well, and logged the pattern in BCPE (`entry #31`, `index-in-memory-vec-rebuild-open`).

---

## 4. Verification & Earnest Integration
- **`cargo test` (`D:\Projet\earnest-db`)**: **`15/15` passed, `0` failed** (`5` unit tests in `0.02s` + `10` integration tests in `0.32s`, including simulated WAL crash `0xFF` recovery, `query_where` offset/limit, 2-hop graph BFS + multi-label chain, BM25 trigram ranking, cosine top-k vector search, 8-reader/4-writer concurrency, `compact()`, `unrelate()`, and DSL execution).
- **`cargo clippy --all-targets -- -D warnings`**: **0 warnings** (`0.63s`).
- **Delivered Modules**:
  - `src/value.rs`: deterministic LE binary codec for 8 `Value` variants + `RecordId`.
  - `src/doc.rs`: transactional CRUD (`doc:<table>:<id>`) + `meta:tables` / `meta:cat:<table>` catalogues + `Filter`/`Query`.
  - `src/graph.rs`: directed edges (`edge_out:`/`edge_in:`) + sorted adjacency lists + cycle-safe BFS.
  - `src/search.rs`: trigram BM25 FTS + `f32` cosine vector index.
  - `src/db.rs`: thread-safe `EarnestDb` (`Arc<RwLock<Inner>>`, `TableHandle`, `compact()`).
  - `src/server.rs`: mini-DSL `execute()`.
- **Integrated into Repository**: copied into [`crates/earnest-db`](../crates/earnest-db) (`kv-wal-engine = { path = "../kv-wal-engine" }`) — `cargo test` (`17/17` after hardening, `0.27s` integration) and `cargo clippy --all-targets -- -D warnings` (`0` warnings) verified in-tree.

---

## 5. Hardening, Release Benchmark & BCPE Phase 1–2 Integration
- **Hardening (`crates/earnest-db/src/db.rs` & `tests/integration.rs`)**:
  - **OS Exclusive Lock (`earnest.lock` via `File::try_lock()`)**: prevents two processes from opening the same `earnest.wal` concurrently (`DbError::Locked`), automatically released by the OS on drop/crash.
  - **Persistent Sequential Counter (`next_id(table)`)**: atomic transactional `meta:seq:<table>` counter for monotonic integer IDs (`entry_id`).
  - **Naked `Arc<EarnestDb>` Concurrency**: `concurrent_readers_and_writers_never_error` now exercises `Arc<EarnestDb>` directly without an outer `RwLock`.
- **`--release` Benchmark (`crates/earnest-db/examples/bench_db.rs`, `2,000` docs)**:
  - **Fill** (`2,000` inserts + WAL + FTS + Vec): `1,691.34 ms` (**`1,182 ops/s`**)
  - **Relate** (`200` graph edges): `89.64 ms` (**`2,231 ops/s`**)
  - **Point Get** (`1,000` reads): `1.25 ms` (**`797,321 ops/s`**)
  - **Query Where** (`20` filtered scans): `67.62 ms` (**`296 q/s`**, `400` hits)
  - **Graph BFS** (`depth=5`, `200` traversals): `1.61 ms` (**`124,077 q/s`**, `1,000` nodes)
  - **FTS BM25** (`200` queries): `2,337.05 ms` (**`86 q/s`**, `2,000` hits)
  - **Vec Cosine** (`200` queries): `63.97 ms` (**`3,127 q/s`**, `1,000` hits)
  - **Compact**: **`24.00 ms`**
  - **Drain** (`2,000` deletes + WAL + index cleanup): `1,684.47 ms` (**`1,187 ops/s`**, `remaining=0`)
- **BCPE Single-Owner Bridge (`earnest-bcpe` + `earnest-ide`)**:
  - `earnest-bcpe/src/db/earnest_store.rs`: `BcpeEarnestStore` with SQLite `kb.db` → `earnest-db` importer (`products`, `entries`, `entry_deps`, `incidents`), graph BFS, and FTS BM25.
  - `earnest-bcpe/src/server.rs` (`kb http-serve`): single-owner HTTP server + FIFO `mpsc` queue (`KbQueue`) serializing multi-client writes (`queue_serializes_concurrent_http_clients_without_errors`, `6/6` `earnest-bcpe` unit tests OK).
  - `earnest-ide/core/src/server/mod.rs`: `try_proxy_bcpe_http` routes `/api/ide/kb/*` through `earnest-bcpe` (`EARNEST_BCPE_HTTP_URL` / `http://127.0.0.1:4190`) with transparent SQLite fallback (`29/29` `earnest-ide-core` unit tests OK).
