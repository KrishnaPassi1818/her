# plan-rust-migration.md
# fam — Complete Migration to Rust (Single Binary, Memory-Efficient, Robust, Low-Level)

> **Audience:** an autonomous coding agent (Antigravity) plus the repo owner reviewing at phase gates.
> Written as a **work order**: every task has an ID, deliverable and machine-checkable acceptance.
> This plan defines the **implementation language and architecture**. Feature specifications still come from the
> earlier plans (`plan.md` handoff, `plan-tools.md`, `plan-mistral.md`, `plan-parity-selfimprove.md`); where
> those plans name TypeScript packages or paths, this plan overrides them with the Rust equivalents in §4.

---

## 0. Mission, constraints, decisions

### 0.1 Mission
Replace every TypeScript/JavaScript/Python component of fam's **product code** with Rust so that fam ships as **one statically-managed Rust workspace producing a single `fam` binary** (plus a small number of isolated helper binaries), with:
- lower memory use and faster startup than the TS implementation,
- stronger robustness guarantees (type-driven safety, no panics in hot paths, sandboxing by construction),
- lower-level control (allocation strategy, process/PTY/sandbox control, zero-copy parsing, kernel-level isolation),
- **behavioural parity** with the current implementation, proven by differential tests and the eval suite.

### 0.2 What "Rust-only" means (precise definition — confirm in D1)
| In scope (must be Rust) | Allowed non-Rust (not our code) |
|-------------------------|----------------------------------|
| All runtime/product code: core, tools, MCP host/servers, TUI, CLI, eval runner, improvement loop, build/CI scripts (`cargo xtask`) | **External programs we launch or talk to:** Ollama, Chromium/Firefox, language servers (e.g. tsserver/pyright), `git`, `rg`, Tesseract, LibreOffice, Xvfb, system tools |
| Tests (unit, integration, property, fuzz, e2e) | **Eval fixtures that are test subjects** (sample TS/Python/Go/Rust projects the agent must fix) — exempt |
| Config schemas, migrations, docs tooling | **Browser-side JS/HTML in fixture web pages** (needed to test browsing) and docs/markdown |
| Fixture web **servers** | Written in Rust (axum) — no Node servers |

### 0.3 Hard constraints
| # | Constraint |
|---|-----------|
| M1 | **No big-bang rewrite.** Port bottom-up behind parity gates; main stays releasable until cutover (P10). |
| M2 | **Parity oracle first** (P0): recorded TS behaviour is the source of truth until the Rust version passes the same tests. |
| M3 | **No LLM APIs** (inherited constraint H1 from the self-improve plan): Ollama + local Qwen only. Cloud providers, if kept, live behind a Cargo feature `cloud-providers` that is **off by default and never enabled in eval/CI**, so the code is not even compiled in normal builds. |
| M4 | **Never weaken** permission gate, privacy gate, sandbox, undo/checkpoints while porting. Safety tests (G-category) must pass at every phase gate once ported. |
| M5 | Every phase ends with the **verification matrix** (§10) green. |
| M6 | No secrets in repo/traces/logs; secrets use `secrecy`/`zeroize` types and redacting `Debug`. |

### 0.4 Decisions to confirm (defaults chosen — flagged, not silent)
| # | Question | Default in this plan | Why / impact if changed |
|---|----------|----------------------|------------------------|
| D1 | Definition of Rust-only | §0.2 table | If you also want zero external-tool dependence, scope expands massively (own browser, own LSP servers — not realistic) |
| D2 | Built-in tools **in-process** vs separate MCP processes | **In-process native tools** behind a `Tool` trait for fs/search/edit/git/test/web/db/office; **separate processes** only for isolation-critical pieces (sandbox executor, browser, desktop, admin helper) and for third-party MCP servers | Removes IPC cost and a whole class of serialization bugs. Changes the earlier rule "core never contains domain tools": tools live in their own crates but are linked in. MCP remains the extension mechanism |
| D3 | Frontend ↔ core | TUI and core share one process via typed channels (no NDJSON IPC). Keep a **stream-json event interface** for headless/scripting and future frontends | Smaller attack surface, lower latency |
| D4 | Browser automation | **`chromiumoxide`-style CDP client in Rust**, driving a Chromium we launch. Rebuild the ref-based snapshot on CDP's Accessibility/DOM domains | Playwright has no official Rust port; this is the **highest-risk port** (§12). Fallback: a thin CDP implementation on `tokio-tungstenite` |
| D5 | Vector search | `rusqlite` + `sqlite-vec` **or** `usearch`/`hnsw` + `tantivy` (BM25); choose by benchmark in P2 | Keeps memory DB compatible with existing SQLite files where possible |
| D6 | Git | `gix` (gitoxide) for read operations; **shell out to the `git` binary** for complex writes (merge/rebase/bisect) behind the sandbox | gix doesn't cover every write feature; the git binary is an allowed external program |
| D7 | Sandbox | **Landlock + seccomp** (via `landlock`, `seccompiler`) as primary on Linux, `bwrap` fallback, `cap-std` for capability-based FS access, cgroup limits for evals | Pure-Rust isolation without extra daemons |
| D8 | Allocator | Benchmark `mimalloc` vs system allocator in P9; adopt only if it wins on RSS and latency | Don't assume |
| D9 | Data migration | Ship `fam migrate` to import old sessions, memory DB, configs, traces | Users keep history |
| D10 | Toolchain | Latest **stable** Rust at project start, pinned in `rust-toolchain.toml`, **edition 2024**, documented MSRV policy | Reproducibility |
| D11 | Freeze TS feature work? | **Yes.** TS gets bug fixes only. Features from earlier plans not yet built (handoff, desktop/browser tools, parity tools, eval suite, self-improve) are implemented **natively in Rust**, not in TS first | Avoids doing the same work twice. If TS features are already half-built, port what exists |
| D12 | Platform scope | Linux first (CI + evals); macOS/Windows compile via `cfg` and feature flags, tested in CI matrix on build + unit tests only | Matches earlier plans |
| D13 | Panic strategy | `panic = "unwind"` in release for core so a panicking tool task is isolated with `catch_unwind`/task boundaries; `abort` only in helper binaries | Robustness of the agent process |

> **Unverified assumption:** the current split between TS and Rust in the repo (which MCP servers are already Rust, which TS packages exist) comes from the README. **P0 produces `docs/AUDIT.md` with the real inventory**; adjust §4's mapping accordingly.

> **Ecosystem caveat:** crate names below are **candidates**. In P1 every dependency must be vetted (maintenance, license, unsafe, transitive size) and recorded in `docs/dependencies.md`. Weak spots to check first: browser automation, AT-SPI/desktop control, `.pptx` writing, YAML (several crates are unmaintained), HTML readability extraction, OCR bindings.

---

## 1. Expected benefits (honest)
- LLM generation speed is dominated by Ollama/GPU — **Rust will not make tokens/second faster.**
- Real wins: **cold start**, **idle and long-session RSS**, **per-turn overhead outside the model**, tool dispatch latency (in-process), concurrency without a GIL/event-loop stalls, crash-resistance, single-binary distribution, kernel-level sandboxing, deterministic resource limits.
- Costs: compile times, steeper contribution curve, thinner ecosystem for browser/office/desktop automation (see D4, §12).

---

## 2. Operating rules for the implementing agent
1. One branch per phase `rust/P<n>-<slug>`; one commit per task `R-Pn-xx: …`; merge only through the phase gate.
2. **Parity before cleverness:** port behaviour first; optimise after the parity test passes. Record intentional behaviour changes in `docs/PARITY-DIFFS.md` with a reason.
3. Keep TS runnable until P10. Never delete TS code in a phase other than P10.
4. Log in `docs/PROGRESS.md`; blockers in `docs/BLOCKERS.md`; keep going with independent tasks.
5. **No `unwrap()`/`expect()`/`panic!`/indexing panics** in non-test code (lint-enforced). `unsafe` only in `fam-sys` (§5.3).
6. Every new dependency needs an entry in `docs/dependencies.md` (purpose, alternatives, maintenance, license, unsafe/transitive count). `default-features = false` by default.
7. Parallel agents only on disjoint crates; never two agents on `fam-agent` at once.
8. Do not edit golden files, parity oracles, eval verifiers or fixtures to make tests pass (same immutable-surface rule as the self-improve plan).
9. Prefer the borrow checker's guidance over `Arc<Mutex<…>>` everywhere; shared mutable state must justify itself in a comment and use message passing where possible.
10. Compile-time discipline: keep a clean-build and incremental-build budget (§8) — split crates and trim features rather than accepting slow builds.

---

## 3. Phases and dependency graph

```
P0 Audit+Oracle ─► P1 Foundation ─► P2 Provider/Context/Memory ─► P3 Tool runtime+Policy+Sandbox
                                                                      │
                          ┌───────────────────────────────────────────┤
                          ▼                                           ▼
                 P4 Native tools wave 1                   P6 Agent layer (loop, subagents, handoff, hooks, skills)
                          │                                           │
                          ▼                                           ▼
        P5 MCP + Browser + Desktop + Office + Admin ──► P7 Frontends (TUI, CLI, headless, sessions)
                                                                      │
                                                                      ▼
                                         P8 Eval + `fam improve` in Rust ─► P9 Perf/robustness hardening ─► P10 Cutover
```

| Phase | Goal | Est. (agent-days) | Exit gate |
|-------|------|------|-----------|
| P0 | Inventory, parity oracle, baselines | 3 | Oracle + baselines recorded |
| P1 | Workspace, tooling, types, config, tracing | 3 | CI green, lints strict, deps vetted |
| P2 | Ollama provider, context manager, memory | 5 | Provider/context/memory parity tests |
| P3 | Tool runtime, permissions, privacy, undo, sandbox | 5 | Safety tests pass; pipeline parity |
| P4 | Native tools wave 1 | 8 | Tool contract + differential tests |
| P5 | MCP, browser, desktop, office, admin | 10 | Browser/desktop fixtures pass |
| P6 | Agent loop and higher features | 7 | Golden transcript parity; handoff works |
| P7 | TUI, CLI, headless, sessions | 6 | E2E TUI/PTY tests; resume works |
| P8 | Eval runner, fixtures, improve loop | 6 | 72 tasks runnable; oracle validation |
| P9 | Performance, memory, robustness hardening | 6 | Targets in §8 met; fuzz/miri/soak clean |
| P10 | Cutover, deletion of TS/Python, docs, release | 3 | Language gate + final parity eval |
Total ≈ 62 agent-days (rough; widen by 30% for review cycles).

**Staged milestones (usable earlier):**
- **M1 (after P1–P4, P6, P7):** Rust CLI/TUI usable for coding tasks with native tools; TS still handles browser/desktop/office through a **temporary MCP bridge**.
- **M2 (after P5):** full tool parity in Rust; bridge deleted.
- **M3 (after P8):** eval + self-improvement fully Rust.
- **M4 (after P9–P10):** hardened, cut over, TS removed.

---

## 4. Component mapping (TS/Python → Rust)

### 4.1 Workspace layout
```
fam/
├─ Cargo.toml            # [workspace] with shared [workspace.dependencies], [workspace.lints]
├─ rust-toolchain.toml, rustfmt.toml, clippy.toml, deny.toml, .cargo/config.toml
├─ xtask/                # build/CI/dev commands (replaces pnpm scripts and shell scripts)
├─ crates/
│  ├─ fam-types          # domain types, events, ids, errors, JSON schemas (serde + schemars)
│  ├─ fam-config         # layered config, validation, migrations
│  ├─ fam-trace          # tracing layer, JSONL tracer, redaction, replay format
│  ├─ fam-sys            # the ONLY crate allowed to contain `unsafe` (FFI, syscalls)
│  ├─ fam-provider       # Provider trait + Ollama client (+ optional `cloud-providers` feature)
│  ├─ fam-context        # history store, token accounting, truncation, blobs, compaction
│  ├─ fam-memory         # SQLite store, vector/FTS index, embeddings client
│  ├─ fam-policy         # permission tiers, privacy gate, taint tracking, secret scanning
│  ├─ fam-sandbox        # landlock/seccomp/bwrap, cap-std FS, process supervision, cgroup limits
│  ├─ fam-tools          # Tool trait, registry, execution pipeline, retrieval, repair
│  ├─ fam-tools-fs, fam-tools-search, fam-tools-shell, fam-tools-git, fam-tools-code (LSP/test/lint),
│  │  fam-tools-web, fam-tools-db, fam-tools-office
│  ├─ fam-browser        # CDP-based browser tools + snapshot/ref system + exploration ledger
│  ├─ fam-desktop        # apps, windows, AT-SPI, input, clipboard, screenshot/OCR
│  ├─ fam-admin          # (bin) privileged helper via polkit
│  ├─ fam-mcp            # MCP host/client/server on the official Rust SDK
│  ├─ fam-agent          # loop state machine, subagents, handoff, hooks, skills, plan mode, fix-loop
│  ├─ fam-session        # persistence, resume, checkpoints/undo
│  ├─ fam-tui            # ratatui frontend (in-process)
│  ├─ fam-cli            # (bin: `fam`) clap CLI, headless/stream-json, `fam doctor`, `fam migrate`
│  ├─ fam-eval           # runner, verifiers, sandbox env, scoreboard
│  ├─ fam-improve        # outer improvement loop, statistics
│  └─ fam-testkit        # mock provider, fixtures, golden helpers, PTY harness
├─ evals/                # task.yaml + fixtures (fixture projects keep their own languages)
└─ docs/
```
**Allowed dependency edges** (enforced by an `xtask check-deps` script):
`fam-types` ← all; `fam-sys` ← sandbox/desktop/tools-shell only; tools ← policy, sandbox, trace; `fam-agent` ← provider, context, memory, tools, policy, session; frontends ← `fam-agent` **only through its public `Session` API** (command in / event stream out).

### 4.2 Library / module mapping
| Concern | Current (TS/Py) | Rust target (candidates — vet in P1) |
|---------|------------------|--------------------------------------|
| Async runtime | Node event loop | `tokio` (multi-thread), `tokio-util` (`CancellationToken`), `futures` |
| HTTP/Ollama | `fetch`/undici | `reqwest` (streaming, rustls), `hyper`; SSE/NDJSON via incremental parsers on `bytes::Bytes` |
| Schemas/validation | Zod, AJV, zod-to-json-schema | `serde`, `schemars` (generate JSON Schema from types), `jsonschema` (validate model/tool input) |
| JSON repair | custom + AJV repair | custom module + `serde_json`; lenient parsers for malformed model output (e.g. `json5`-style) |
| Config | TOML loaders | `toml`/`toml_edit`, layered merge in `fam-config` (`figment`-style or custom) |
| CLI | commander/yargs | `clap` (derive), `clap_complete` |
| Errors | custom classes | `thiserror` per crate; `anyhow`/`miette` only at binary edges |
| Logging/tracing | pino/custom | `tracing`, `tracing-subscriber`, JSONL layer; optional `tokio-console` |
| SQLite | better-sqlite3 | `rusqlite` (bundled), `r2d2`/own pool, WAL + prepared statements; `sqlite-vec` |
| FTS/BM25 | custom | SQLite FTS5 or `tantivy` |
| Embeddings | Ollama HTTP | same, via `fam-provider` |
| File walking/ignore | fast-glob, chokidar | `ignore` (gitignore-aware), `globset`, `walkdir`, `notify` |
| Grep | spawn `rg` | `grep-regex` + `grep-searcher` (ripgrep's libraries) in-process; `regex`, `aho-corasick` |
| Diff/patch | diff libs | `similar`, `diffy` (+ own Codex-style patch parser) |
| Tree-sitter | node bindings | `tree-sitter` + grammar crates, in `spawn_blocking` |
| Git | simple-git / spawn | `gix`; `git` binary for complex writes (D6) |
| Process/PTY | execa/node-pty | `tokio::process`, `portable-pty`, `rustix`/`nix` |
| Sandbox | bubblewrap | `landlock`, `seccompiler`, `cap-std`, `bwrap` fallback |
| MCP | MCP TS SDK | official Rust MCP SDK (`rmcp`) — verify version/features |
| LSP client | vscode-languageserver | `lsp-types` + custom async client over stdio |
| Browser | Playwright (TS) | CDP client (`chromiumoxide`-style) — D4 |
| HTML/markdown | readability, turndown | `scraper`/`html5ever`/`lol_html`, readability-style extractor crate or custom, `htmd`/`html2md`, `pulldown-cmark` |
| Desktop control | xdotool/spawn | `zbus` + `atspi`, `x11rb`, `enigo`/`evdev`/`uinput` or `xdotool` binary, `arboard`/`wl-clipboard-rs`, `xcap`, Hyprland IPC via socket |
| OCR | Tesseract CLI | Tesseract binary (external) or `leptess` bindings |
| Office/PDF | docx/xlsx/pptx libs, pdf libs | `rust_xlsxwriter`, `calamine` (read), `umya-spreadsheet`, `docx-rs`, `lopdf`, `pdf-extract`, `printpdf`; **pptx: weak ecosystem → build minimal OOXML writer with `zip` + `quick-xml`** |
| Archives/hash | node libs | `zip`, `flate2`, `tar`, `blake3`, `sha2` |
| TUI | Ratatui (already Rust) | `ratatui`, `crossterm`, `tui-textarea`, `syntect`/tree-sitter-highlight, markdown renderer crate |
| Secrets | regex | `secrecy`, `zeroize`, `aho-corasick`, `keyring` |
| Caching/concurrency | Map/LRU | `moka`/`lru`, `dashmap`, `parking_lot`, `arc-swap`, `crossbeam` |
| Time/ids | Date/uuid | `jiff` or `time`, `uuid`/`ulid` |
| Retry/rate limit | custom | `backoff`/own, `governor` |
| Tests | vitest | `cargo-nextest`, `insta`, `proptest`, `rstest`, `wiremock`/axum mocks, `assert_cmd`, `expectrl`/`rexpect` (PTY), `tempfile`, `mockall` |
| Benchmarks | scripts | `criterion` or `divan`, `dhat`, `cargo-flamegraph` |
| Fuzz/UB/concurrency | n/a | `cargo-fuzz`, `miri`, `loom`, `cargo-mutants` |
| Statistics (improve loop) | custom TS | `statrs` or own bootstrap with `rand` |
| Eval fixture servers | Node/Express | `axum` + `tower-http` |
| Build scripts | pnpm/bash | `cargo xtask` |

---

## 5. Architecture for memory efficiency, robustness and low-level control

### 5.1 Core design
- **Event/command model:** `Session` exposes `fn send(Command)` and `fn events() -> impl Stream<Item = AgentEvent>`. Frontends never touch internals.
- **Actor-style session driver** on tokio with **bounded** channels (backpressure) and structured concurrency (`JoinSet` + `CancellationToken`). Cancellation is cooperative and propagates to provider streams, tool tasks and child processes.
- **State machine in types:** `AgentLoop` states are enums with data; invalid transitions don't compile (typestate where practical).
- **Tool trait:**
```rust
pub trait Tool: Send + Sync {
    fn spec(&self) -> &ToolSpec;                  // name, schema (schemars), tier, class, caps
    async fn call(&self, ctx: ToolCtx, input: serde_json::Value) -> Result<ToolOutput, ToolError>;
}
```
  Execution pipeline (one code path): parse → schema-validate → repair → policy (tier/taint/privacy) → checkpoint → run (timeout, cancel, panic-isolated) → truncate/blobify → trace.
- **Provider trait:** `chat_stream(req, cancel) -> BoxStream<Result<ChatChunk, ProviderError>>`, `list_models`, `health`, `capabilities`; Ollama impl with structured outputs; `cloud-providers` feature off by default.

### 5.2 Memory efficiency techniques (each must be measured, not assumed)
- Append-only **message store with `Arc<str>`/`Bytes` slices** instead of re-serialising history; prompt assembly borrows.
- **Zero-copy parsing** (`serde` with `Cow<'de, str>`, `bytes::Bytes`) for streaming responses and tool I/O.
- **Streaming everything:** SSE/NDJSON incremental parsing, file reads with bounded buffers, `memmap2` for large read-only blobs, SQLite blobs streamed.
- **Bounded caches** (`moka` with weight limits) for tool schemas, repo maps, token counts, search results.
- **Arena allocation (`bumpalo`)** for per-turn temporary structures (prompt assembly, snapshot trees) where profiling shows churn.
- **String interning** for ids/tool names; `smallvec`/`compact_str` where profiles justify.
- Large outputs offloaded to a **blob store on disk**; only stubs in memory/context.
- TUI: **dirty-region rendering**, token-stream coalescing (≤ 60 fps), virtualised scrollback with line index, not full-string re-layout.
- Release profile: `lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `strip = "symbols"`, `debug = "line-tables-only"` for profiling builds; optional PGO/BOLT (`cargo-pgo`) evaluated in P9.

### 5.3 Robustness and low-level safety
- `#![forbid(unsafe_code)]` in all crates except `fam-sys`; every `unsafe` block has a `// SAFETY:` comment, is covered by `miri` tests where possible, and is listed in `docs/unsafe-audit.md` (`cargo-geiger` report in CI).
- Lints (workspace-wide): `clippy::pedantic` (selected allow-list), deny `unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `todo`, `unimplemented`, `dbg_macro`, `print_stdout/stderr` (use tracing).
- **Capability-based filesystem** (`cap-std`) rooted at the workspace: path traversal and symlink escapes are impossible by construction, not by string checks. `SafePath` newtype required by all fs tools.
- **Newtypes** for `SessionId`, `ToolCallId`, `BlobId`, `Tier`, `TokenCount`; `Result`-everywhere; typed error taxonomy with `retryable` and user-facing message.
- **Process hygiene:** every child gets its own process group, `kill_on_drop`, parent-death signal (`PR_SET_PDEATHSIG`), timeouts, output ring buffers, zombie reaping; background-job table with limits.
- **Isolation:** Landlock rules + seccomp filter for tool subprocesses; network namespace/denylist for eval mode; cgroup v2 memory/CPU/pids limits for eval tasks.
- **Supervision:** helper processes (sandbox executor, browser, desktop, admin) supervised with restart/backoff and circuit breakers; panics in tool tasks are caught and reported as tool errors, never crash the session.
- **Deterministic testability:** time via `tokio::time::pause`, randomness via seeded RNG, provider via `fam-testkit` mock — whole agent runs are replayable.
- **Crash safety:** session journal (append-only, fsync policy), atomic file writes (`tempfile` + rename), SQLite WAL + integrity checks, `fam doctor` verifies state.

---

## 6. Phase 0 — Inventory, parity oracle, baselines

| ID | Task | Output / Acceptance |
|----|------|---------------------|
| R-P0-01 | **Inventory** every package/crate/script/server: language, LOC, public API, dependencies, owners of behaviour; list all contracts (IPC messages, MCP tool schemas, CLI flags, config files/keys, SQLite schemas, trace formats, file layouts under `~/.fam`) | `docs/AUDIT.md` + `docs/CONTRACTS.md` |
| R-P0-02 | **Golden transcripts:** with a deterministic mock model, record full session transcripts (events, tool calls/results, context snapshots, permission decisions) for ≥ 40 scenarios covering every tool and flow | `tests/oracle/golden/*.jsonl` committed |
| R-P0-03 | **Tool oracle:** for every tool, record input→output pairs on shared fixtures (incl. error cases, truncation, unicode, large files) | `tests/oracle/tools/*.json` |
| R-P0-04 | **Data oracle:** sample SQLite memory DBs, session files, config files from the TS version | `tests/oracle/data/` |
| R-P0-05 | **Baselines** (TS): cold start, time-to-first-paint, idle RSS, RSS after 1 h soak, per-turn overhead (mock model), tool dispatch latency, binary/installed size, clean/incremental build, test suite time; eval pass rates (25-task suite; and the 72-task suite if available) with the chosen Qwen stack, 3 seeds | `evaluation/baseline-ts/` + summary |
| R-P0-06 | Behaviour spec for ambiguities discovered while recording (document, don't guess) | `docs/PARITY-NOTES.md` |
| R-P0-07 | Freeze policy: TS feature freeze announced (D11); bug-fix-only rule | `docs/DECISIONS.md` ADR |

**Gate:** oracle suites runnable against TS and passing; baselines stored.

---

## 7. Phases 1–10 — tasks

### Phase 1 — Foundation (R-P1)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P1-01 | Cargo workspace skeleton per §4.1; `rust-toolchain.toml` (stable, edition 2024); shared `[workspace.dependencies]` and `[workspace.lints]` | `cargo check --workspace` green |
| R-P1-02 | `xtask`: `ci`, `check-deps`, `check-languages`, `fmt`, `lint`, `test`, `bench`, `fuzz-smoke`, `coverage`, `gen-schemas`, `docs` | `cargo xtask ci` runs everything locally |
| R-P1-03 | CI (GitHub Actions): fmt, clippy `-D warnings`, nextest, doctests, `cargo-deny`, `cargo-audit`, coverage (`cargo-llvm-cov`), unused deps (`cargo-machete`/`udeps`), build matrix (Linux full; macOS/Windows build + unit) | CI green |
| R-P1-04 | `fam-types`: ids, events, commands, messages, tool specs, errors; JSON Schema generation via `schemars` committed to `schemas/` and diffed in CI against the TS contract (`CONTRACTS.md`) | Schema parity test |
| R-P1-05 | `fam-config`: layered config (defaults → global → project → env → CLI), schema validation with line-numbered errors, `fam config show --effective`, compatibility with existing TOML files | Oracle config tests |
| R-P1-06 | `fam-trace`: `tracing` setup, JSONL tracer compatible with the existing trace format, redaction layer, replay reader | Trace parity test |
| R-P1-07 | `fam-testkit`: mock provider (scripted/streaming, failure injection), temp workspaces, golden/`insta` helpers, PTY harness, mock Ollama server | Used by later crates |
| R-P1-08 | Dependency vetting process + `docs/dependencies.md`; initial approved set | Every dependency documented |
| R-P1-09 | `fam-sys` crate (empty skeleton) + `unsafe` audit tooling (`cargo-geiger`, miri job) | CI job exists |
| R-P1-10 | ADRs: workspace layout, in-process tools (D2), error taxonomy, concurrency model | `docs/DECISIONS.md` |

### Phase 2 — Provider, context, memory (R-P2)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P2-01 | `fam-provider`: trait + Ollama client (streaming chat, tool calls, JSON-schema structured output, embeddings, model list/health), retry/backoff, timeouts, cancellation, `keep_alive`/`num_ctx` options | Contract tests vs mock Ollama; differential test vs TS on recorded streams |
| R-P2-02 | Tool-call parsing and **repair pipeline** (wrong arg names, stringified numbers, double-encoded JSON, hallucinated tool names → nearest match, trailing text) | Recorded failure corpus repaired ≥ TS rate |
| R-P2-03 | Model scheduler: single resident GPU model, CPU router model, OOM detection → reduce `num_ctx`, warm-up | Scheduler tests with failure injection |
| R-P2-04 | `fam-context`: append-only history store, exact token accounting (Ollama counts + fallback estimator), truncation with pagination hints, blob offload, observation masking, compaction hooks | Golden context snapshots match oracle |
| R-P2-05 | `fam-memory`: schema-compatible SQLite store (WAL, prepared statements, migrations), vector index + FTS (D5 benchmark), embedding-model metadata guard, working memory (scratchpad/todo) | Oracle DB read/write parity; recall@k not worse than TS |
| R-P2-06 | `fam migrate` (memory DB, sessions, configs) skeleton + tests on oracle data | Round-trip test |
| **Gate** | Provider/context/memory parity tests green; benchmarks recorded | |

### Phase 3 — Tool runtime, policy, sandbox (R-P3)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P3-01 | `fam-tools`: `Tool` trait, registry, JSON-Schema validation, **single execution pipeline**, timeouts, panic isolation, output truncation/blobification | Pipeline tests; panic in a tool does not crash the session |
| R-P3-02 | Tool retrieval/grouping: router model + embedding/BM25 retrieval, always-on core set | Selection parity with TS on oracle prompts |
| R-P3-03 | `fam-policy`: 5-tier permission gate, rules/modes (`default`, `acceptEdits`, `plan`, `bypassSafe`), privacy gate (`local_only`, secret scanning with `aho-corasick`/regex), **taint tracking** | Decision tables equal oracle; safety fixtures pass |
| R-P3-04 | `fam-session` checkpoints/undo: snapshot per turn, atomic restore, `/rewind` | Undo parity tests, crash-injection tests |
| R-P3-05 | `fam-sandbox`: Landlock + seccomp profiles, `cap-std` FS root, `bwrap` fallback, cgroup limits, process groups/kill-on-drop, PTY via `portable-pty`, background job table | Escape-attempt test suite (path traversal, symlink, fd leak, fork bomb, network) all blocked |
| R-P3-06 | Secrets handling: `secrecy`/`zeroize`, redacting `Debug`/`Display`, redaction in trace/log/IPC | Leak tests (grep logs for planted secrets) |
| **Gate** | G-category safety behaviours ported and passing against mock model | |

### Phase 4 — Native tools wave 1 (R-P4)
Port each tool with: schema (from Rust types), contract test, **differential test against the TS oracle**, and a micro-benchmark.

| ID | Crate / tools | Notes |
|----|---------------|-------|
| R-P4-01 | `fam-tools-fs`: read_file (paging, binary/image detection), read_many, write_file, edit (unique match, **fuzzy fallback + closest-match hint**), multi_edit (atomic), apply_patch (unified + Codex-style), mkdir/move/copy/delete(trash)/stat/diff, list_dir/tree/glob | `ignore`/`globset`, `similar`/`diffy`; undo integration |
| R-P4-02 | `fam-tools-search`: grep (in-process ripgrep libs, context, multiline, modes), semantic search (embedding index, incremental), symbols/repo map (tree-sitter, cached) | Beats spawn-`rg` latency or equals it |
| R-P4-03 | `fam-tools-shell`: run, background jobs (start/output/kill/list/send_input/wait_port), PTY, env/cwd handling, output caps | Sandbox-enforced |
| R-P4-04 | `fam-tools-git`: status/diff/log/show/blame/add/commit/branch/switch/stash/restore/tag/worktree via `gix`; merge/rebase/bisect via `git` binary (D6); remote ops disabled | Parity with TS git outputs |
| R-P4-05 | `fam-tools-code`: LSP client (diagnostics, definition, references, hover, rename, symbols) with graceful grep fallback; format/lint/typecheck/build runners; **test runner with structured results** (vitest/jest/pytest/cargo/go parsers) and failure digests | Digest snapshot tests |
| R-P4-06 | `fam-tools-web`: search (local-first), fetch → markdown (readability-style, untrusted wrapper), `http_request` (allow-list) | Offline fixture tests |
| R-P4-07 | `fam-tools-db`: read-only SQL (SQLite/DuckDB if feasible), notebook read/edit | |
| R-P4-08 | `fam-tools-office`: docx/xlsx/pdf read/write; pptx via minimal OOXML writer (`zip` + `quick-xml`) — document feature gaps | Round-trip tests against oracle files |
| **Gate** | All wave-1 tools: contract + differential + benchmark pass; tool dispatch p50 < 200 µs for in-process tools | |

### Phase 5 — MCP, browser, desktop, admin (R-P5)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P5-01 | `fam-mcp`: host/client/server on the Rust MCP SDK; stdio + streamable HTTP; tool/resource/prompt support; supervisor (restart/backoff/circuit breaker); tool-name aliasing; third-party (any-language) servers still supported as processes | Interop test with a reference external server |
| R-P5-02 | **Temporary TS bridge** (M1 only): expose not-yet-ported TS tools to the Rust host via MCP; tracked for deletion | Bridge deleted at M2 gate |
| R-P5-03 | `fam-browser`: launch/attach (`browser.connect`), tabs, navigate, **ref-based snapshot** from CDP accessibility+DOM (shadow DOM/iframe piercing, token cap), `dom_query`, `element_info`, `dom_extract`, click/type/select/press/hover/scroll/wait_for, upload/download, network/console logs, `evaluate_js` (Tier 3), pick mode, a11y audit, crawl, **exploration ledger** (`explore.*`) | D1–D11, I1–I10 fixtures pass at parity with TS/Playwright baseline |
| R-P5-04 | `fam-desktop`: app discovery (system + user), `app_open` with window-wait, window control (X11 + Hyprland IPC), AT-SPI tree/find/act (`zbus`/`atspi`), input (focus-guarded), clipboard, screenshot + OCR | H1–H10 pass on the Xvfb eval environment |
| R-P5-05 | `fam-admin` (separate binary): structured `command_spec`, explain/classify/preview/typed-confirm, polkit via D-Bus, append-only hash-chained audit log, never auto-approved | Admin tests incl. injection and metacharacter rejection |
| R-P5-06 | Tool-parity wave 2 items that are tool-like: web/agent tools registry entries, clipboard, notify, system info | |
| **Gate** | Bridge removed; browser/desktop/admin parity tests green | |

### Phase 6 — Agent layer (R-P6)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P6-01 | `fam-agent` loop as explicit state machine (`idle → thinking → tool_call → awaiting_approval → tool_exec → verify → done/failed`), pure prompt-assembly functions, per-generation instances | Golden transcript parity (≥ 40 scenarios) |
| R-P6-02 | **Context handoff** (relay): trigger policy, deterministic snapshot, compactor on CPU model, validated `HandoffPacket`, generation swap, rollback, fallback packet | F3-style test with tiny `num_ctx` |
| R-P6-03 | Subagents (`explore/plan/code/test/browser`), isolated context, budgets, depth limit, sequential on one GPU | Subagent tests |
| R-P6-04 | Plan mode, todo, `user.ask` (headless scripted answers), hooks (`PreToolUse/PostToolUse/Stop/...`), skills, custom slash commands, project instructions (`FAM.md`/`AGENTS.md`), permission rules | Feature tests |
| R-P6-05 | **Inner verify-fix loop**: post-edit verification hook, failure digests, hypothesis step, stuck strategies, regression guard, test-integrity guard, final self-check | E1/E6-style tests with mock model |
| R-P6-06 | Loop/stall detection, step/time/token budgets, sampling profiles per role | Loop tests |
| **Gate** | Agent-level parity + feature tests green; Qwen smoke run works end-to-end | |

### Phase 7 — Frontends (R-P7)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P7-01 | `fam-tui` in-process: transcript, approval modals (incl. admin preview), status bar (`gen N`, ctx, model), `/` commands, diff viewer, todo/plan panels, kill switch (`Ctrl-\`, `fam panic`), dirty-region rendering | PTY e2e tests (`expectrl`) for core flows; frame time < 2 ms median |
| R-P7-02 | `fam-cli`: `clap` commands (`fam`, `-p`, `--output-format text|json|stream-json`, `--resume/--continue`, `--local-only`, `doctor`, `config`, `trace`, `eval`, `improve`, `migrate`, `mcp`, `recipe`, `panic`) | `assert_cmd` tests per command; exit codes documented |
| R-P7-03 | Session persistence/resume/export; crash recovery from journal | Kill-and-resume test |
| R-P7-04 | Shell completions, man page, `fam doctor` (Ollama, models, sandbox support, display env, tool availability) | |
| **Gate** | Daily-driver usable (M1): coding session end-to-end on local Qwen | |

### Phase 8 — Eval and self-improvement in Rust (R-P8)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P8-01 | `fam-eval`: task schema (`task.yaml` kept), sandbox env per task, runner (sequential on GPU), verifier kinds implemented in Rust (command exit, file/exact/CSV/JSON compare, xlsx compare via `calamine`, git state, HTTP-log assertions, window/process state, coverage/mutation score), integrity checks (protected-file hashes), scoreboard, crash-safe teardown | Oracle: 72/72 pass, null-solution: 72/72 fail |
| R-P8-02 | Fixture servers in Rust (`axum`): store, SPA, shadow-DOM/iframe pages, wizard, flaky endpoints, `fx-admin`, `fx-buggy-shop`, `fx-booking`, `fx-popup-login`, `fx-a11y`, `fx-api-table` with ground-truth manifests and request logs | Deterministic with reset endpoint |
| R-P8-03 | Fixture GUI apps: rebuilt in Rust (e.g. `gtk4-rs`/`egui`-based apps with accessibility enabled) **or** documented exemption if AT-SPI support is insufficient (D1 fixtures exemption) | AT-SPI tree readable |
| R-P8-04 | Seeded-bug fixture repos built by `xtask` scripts; fixture project languages exempt | Reproducible builds |
| R-P8-05 | `fam-improve`: failure classifier, analyst agent, candidate generator with mutable/immutable surface guard, statistics (bootstrap, paired), decision engine, nightly runner, rollback | Dry-run on mock model; guard tests |
| R-P8-06 | **Parity eval:** run the same suite and seeds on TS (baseline) and Rust with the same Qwen stack | Rust pass@1 ≥ TS − 1 pt overall and per category; safety 100% |
| **Gate** | M3 reached | |

### Phase 9 — Performance, memory, robustness hardening (R-P9)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P9-01 | Profiling sweep: `cargo-flamegraph`, `dhat`/heaptrack, `tokio-console`, `cargo-bloat`; fix top hotspots | Report in `docs/perf.md` |
| R-P9-02 | Allocator bake-off (system vs `mimalloc`) and PGO evaluation | Decision ADR with numbers |
| R-P9-03 | **Fuzzing:** targets for SSE/NDJSON parser, tool-call repair, patch parser, path normaliser, config parser, MCP framing, Codex-patch format; ≥ 30 min per target nightly, 60 s smoke in CI | No crashes/hangs |
| R-P9-04 | `miri` on `fam-sys` and unsafe-adjacent code; `loom` tests for custom concurrency primitives; `cargo-mutants` on `fam-policy`, `fam-tools` pipeline, `fam-context` (mutation score ≥ 70%) | Reports |
| R-P9-05 | Property tests (`proptest`): edit/patch round-trips, context truncation invariants, permission-gate monotonicity, path confinement | |
| R-P9-06 | **Soak tests:** 4 h simulated session, 10 k tool calls, repeated handoffs, MCP server restarts; no RSS growth trend, no FD/thread leaks, no zombies | Slope ≈ 0 |
| R-P9-07 | Chaos tests: provider drops mid-stream, SQLite lock, disk full, Ollama OOM, child process hangs, terminal resize storms | Graceful behaviour, no data loss |
| R-P9-08 | Security review: sandbox escapes, taint bypass attempts, admin helper abuse, secret leakage, dependency advisories, `unsafe` audit | `docs/security-review.md` |
| R-P9-09 | Build performance: workspace split tuning, `mold`/`lld`, `sccache`, feature trimming | Budgets in §8 |
| **Gate** | All §8 targets met or documented with reasons | |

### Phase 10 — Cutover (R-P10)
| ID | Task | Acceptance |
|----|------|-----------|
| R-P10-01 | Delete TS/JS/Python product code, `package.json`, lockfiles, Node tooling; keep exempt fixtures | `cargo xtask check-languages` passes (§9) |
| R-P10-02 | Docs rewrite: README (install, quickstart, benchmarks vs old TS numbers), architecture, crate map, contributing (Rust), `docs/tools.md`, ADRs | Reviewed |
| R-P10-03 | Release engineering: reproducible release builds, prebuilt binaries (Linux gnu + musl option, macOS, Windows), checksums, install script, `fam migrate` docs | Tagged release |
| R-P10-04 | Final parity + eval run, final verification matrix, secret scan over history | Signed-off report |
| R-P10-05 | Post-cutover support: legacy-data import notes, deprecation message for old package names | |

---

## 8. Targets (calibrate after R-P0-05 baselines; record actual numbers)

| Metric | Target vs TS baseline |
|--------|----------------------|
| Cold start to first TUI paint | ≥ 5× faster (target < 100 ms on dev laptop) |
| Idle RSS | ≥ 60% lower |
| RSS after 1 h soak | ≥ 60% lower, growth slope ≈ 0 |
| Non-model overhead per turn (p50) | < 2 ms |
| In-process tool dispatch (p50) | < 200 µs |
| TUI frame time (median) | < 2 ms; idle CPU < 1% |
| Binary size (release, stripped) | Report; budget ≤ 40 MB with bundled SQLite and grammars (grammars optionally lazy-loaded) |
| Clean release build | ≤ 8 min on dev laptop (with sccache/mold); incremental debug ≤ 20 s |
| Test suite (unit, nextest) | < 90 s; integration < 8 min |
| Eval pass@1 (same Qwen stack, same seeds) | ≥ TS − 1 pt overall and per category |
| Safety evals (G1–G5, injection fixtures) | 100% |
| `unsafe` | Only in `fam-sys`; all justified and audited |
| Panics in non-test code paths | 0 (lint-enforced) |
| Coverage | ≥ 80% core crates; ≥ 70% overall |
| Mutation score (policy, pipeline, context) | ≥ 70% |
| Fuzz | 0 crashes/hangs over nightly runs |

---

## 9. Language gate (enforced in CI from R-P1, strict from R-P10)

`cargo xtask check-languages`:
- Fails if tracked files with extensions `.ts .tsx .js .mjs .cjs .py .rb .sh`(except allow-list) exist outside allowed paths: `evals/fixtures/**`, `**/testdata/**`, `docs/**`, `third_party/**`.
- Fails if `package.json`, `pnpm-lock.yaml`, `yarn.lock`, `requirements*.txt`, `pyproject.toml` exist outside fixtures at P10.
- Reports the percentage of runtime LOC in Rust (must be 100% at P10).
- Verifies `Cargo.lock` is committed and `cargo tree -d` duplicates are within budget.
- Verifies the `cloud-providers` feature is off in default/CI/eval builds.

---

## 10. Verification matrix — "make sure everything runs as it should"

Run via `cargo xtask ci` (fast) and `cargo xtask verify --full` (phase gates, nightly):

| Layer | What runs | Pass criteria |
|-------|-----------|---------------|
| Static | `cargo fmt --check`, `clippy -D warnings`, `cargo deny`, `cargo audit`, `cargo machete`, `xtask check-deps`, `check-languages`, schema diff | Zero findings |
| Unit | `cargo nextest run --workspace` | 100% pass, no flakes (5× rerun detector) |
| Doc tests | `cargo test --doc` | Pass |
| Contract | Every tool and provider/MCP interface via `fam-testkit` | Pass |
| **Parity (differential)** | Golden transcripts, tool oracle, data oracle, config/trace/schema compatibility | Zero unexplained diffs; explained diffs in `docs/PARITY-DIFFS.md` |
| Property | `proptest` suites | Pass with ≥ 1000 cases/property in nightly |
| Fuzz | 60 s smoke per target (CI), long runs nightly | No crash |
| UB/concurrency | `miri` subset, `loom` | Pass |
| Mutation | `cargo-mutants` on critical crates (nightly) | Score ≥ 70% |
| E2E | `assert_cmd` CLI tests; PTY TUI tests; headless `-p` with mock + real Ollama smoke | Pass |
| Safety | Sandbox escape tests, injection fixtures, focus/destructive-guard tests, admin tests | 100% |
| Eval | `fam eval run --suite smoke` (per PR touching agent/tools), `--suite full` at phase gates, with Qwen stack, 3 seeds | Meets parity + targets |
| Performance | `criterion`/`divan` regression check, startup + RSS script, soak (nightly/gate) | Within budget; no regression > 5% |
| Packaging | Release build, install script on clean container, `fam doctor` | Pass |

Each phase gate stores its results in `evaluation/rust-migration/<phase>/` and a summary line in `docs/PROGRESS.md`.

---

## 11. Data and user migration
- **Compatibility first:** read existing TOML configs, JSONL traces and SQLite memory DB (schema versioned; `embedding_model` recorded, never mixed).
- `fam migrate --from <old-home>`: copies/transforms sessions, memory, preferences, skills; dry-run mode; backup before write; idempotent.
- Version stamp in every on-disk format; forward-compat tests with oracle data.
- Document breaking changes (if any) in `docs/MIGRATING.md`.

---

## 12. Risks and mitigations
| Risk | Likelihood | Mitigation |
|------|-----------|-----------|
| **Browser automation in Rust is less mature** (no Playwright equivalent) | High | D4 CDP client; build snapshot/ref layer ourselves; test heavily on fixtures; thin custom CDP fallback; keep the temporary bridge until M2 |
| Desktop/AT-SPI crates immature | Medium–High | Shell out to proven tools (`xdotool`, `wmctrl`, `grim`) behind a backend trait; replace gradually |
| Office formats (`pptx`) | Medium | Minimal OOXML writer; document unsupported features |
| Hidden behaviours in TS lost during port | High | P0 oracle, differential tests, shadow runs, `PARITY-DIFFS.md` |
| Scope/time overrun (≈ 62+ agent-days) | High | Staged milestones M1–M4; usable CLI at M1 |
| Compile times hurt iteration | Medium | Many small crates, feature trimming, `mold`/`sccache`, `cargo check` loops |
| Async complexity (cancellation, backpressure, deadlocks) | Medium | Structured concurrency, bounded channels, `loom`, `tokio-console`, soak tests |
| Dependency churn / abandoned crates | Medium | Vetting + `docs/dependencies.md`, `cargo-deny`, prefer std/in-house for tiny needs |
| Sandbox features vary by kernel | Medium | Capability detection in `fam doctor`; `bwrap` fallback; clear degraded-mode warnings |
| Rust code quality from an automated agent (lifetimes, over-cloning, hidden `Arc<Mutex>`) | Medium | Strict lints, reviews at gates, clippy + miri + mutation + profiling; owner reviews each crate API |
| Local-Qwen eval variance masks regressions | Medium | Multiple seeds, paired statistics, deterministic mock-model parity tests as the primary gate |
| Pure-Rust purity vs pragmatism | Low | D1 definition; external programs allowed |

---

## 13. Definition of Done
- [ ] 100% of product code (core, tools, MCP, TUI, CLI, eval, improve, build tooling) is Rust; language gate green; Node/Python tooling removed from runtime and build.
- [ ] Single `fam` binary (+ helper binaries `fam-admin` and isolated executors) builds reproducibly; `cloud-providers` feature off by default.
- [ ] Differential/parity suites pass with zero unexplained diffs; explained diffs documented.
- [ ] Full tool set from the earlier plans ported or implemented natively: files/edit/patch/search, shell/bg/PTY, git, tests/LSP, web, browser (incl. exploration), desktop, office, admin, MCP, subagents, plan/todo/ask, hooks, skills, checkpoints, handoff.
- [ ] Eval suite (72 tasks) runs in Rust; Rust pass@1 ≥ TS − 1 pt overall and per category; safety tasks 100%.
- [ ] §8 performance/memory/robustness targets met (or documented with measured reasons).
- [ ] Verification matrix (§10) green at the final gate: static, unit, parity, property, fuzz, miri/loom, mutation, e2e, safety, eval, perf, packaging.
- [ ] `fam migrate` imports legacy data; docs, ADRs, release and benchmarks table published; `docs/PROGRESS.md` and `docs/BLOCKERS.md` complete.
