# Repository Audit (`KrishnaPassi1818/fam`)

Generated during **Phase 0 (T-P0-01)** on branch `phase/P0-audit-baseline`.

## 1. Real Workspace Layout & Path Mapping

| Plan Reference | Actual Path in Repo | Language | Purpose |
|---|---|---|---|
| `packages/shared` | `packages/shared/` | TypeScript | Shared Zod schemas (`config`, `tool`, `message`, `provider`), error taxonomy, logger, token estimator |
| `packages/core` | `packages/core/` | TypeScript | Agent loop, adapters, providers (`ollama`, `gemini`, `mistral`), context manager, router, tool validator/executor/permission/retriever, memory, tracer, backup |
| `packages/mcp-host` | `packages/mcp-host/` | TypeScript | MCP client host (stdio + streamable HTTP), registry bridge, tool aliasing |
| `packages/cli` | `packages/cli/` | TypeScript | `fam` CLI (`commander`), `fam doctor`, TUI IPC session driver, adapter factory |
| `packages/browser` | `packages/browser/` | TypeScript | `BrowserController` interface + `AnarcBrowserController` (`anarc-ctl mcp`), Gmail extractor/summarizer/composer |
| `packages/evals` | `packages/evals/` | TypeScript | Legacy eval runner (`runner.ts`, `loader.ts`) + V3 314-task synthetic benchmark (`v3/`) |
| `packages/improve` | *(not yet created)* | TypeScript | Planned in Phase 7 (`fam improve`) |
| `crates/fam-tui` | `crates/fam-tui/` | Rust | Ratatui terminal UI + NDJSON IPC bridge |
| `crates/fam-platform` | `crates/fam-platform/` | Rust | `PlatformBackend` trait (`LinuxBackend`, `WindowsBackend`, `MockBackend`), `CommandSpec` |
| `servers/fs` | `servers/fs/` | Rust | MCP filesystem server (`rmcp`-style stdio, confinement, `read_file`, `glob`, `grep`, `apply_edit`, `repo_map` via tree-sitter) |
| `servers/sandbox` | `servers/sandbox/` | Rust | MCP sandbox server (`run_command`, `run_code`, `run_python`, `run_node`, `process_status`) |
| `servers/desktop` | `servers/desktop/` | Rust | MCP desktop server (`apps_list`, `apps_search`, `app_open`, `open_url`, `windows_list`, `system_info`) |
| `servers/office` | `servers/office/` | TypeScript | MCP office server (`docx`, `xlsx`, `pptx`, `pdf`, `xlsx_query_sql`, LibreOffice `soffice` manager) |
| `servers/web` | `servers/web/` | TypeScript | MCP web server (`web.search`, `web.fetch`) |
| `servers/code` | *(not yet created)* | TypeScript | Planned in Phase 3 (LSP/diagnostics/test.run) |
| `servers/git` | *(not yet created)* | TypeScript | Planned in Phase 3 (git ops) |
| `config/` | `config/` | TOML | `default.toml`, `models.toml`, `policy.toml`, `privacy.toml`, `providers.toml`, `routing.toml`, `servers.toml` |
| `prompts/` | `prompts/` | Markdown | `core.md`, `roles/*.md`, `profiles/*.md` with front-matter token budgets |
| `evals/` | *(not yet created)* | YAML/TS/Py | Planned in Phase 5 (72-task offline suite + web/repo/GUI fixtures + Xvfb env) |

## 2. Module Size & LOC Inventory

| Module | Files | LOC |
|---|---:|---:|
| `packages/core` | 96 | 17,082 |
| `packages/browser` | 21 | 4,718 |
| `servers/fs` | 11 | 4,156 |
| `scripts` | 24 | 4,014 |
| `packages/evals` | 15 | 3,814 |
| `servers/office` | 32 | 3,743 |
| `packages/cli` | 15 | 2,703 |
| `crates/fam-tui` | 15 | 2,129 |
| `packages/mcp-host` | 14 | 1,634 |
| `crates/fam-platform` | 5 | 1,105 |
| `servers/sandbox` | 6 | 1,044 |
| `packages/shared` | 17 | 1,023 |
| `servers/desktop` | 7 | 1,021 |
| `config` | 7 | 326 |
| `servers/web` | 4 | 262 |
| `prompts` | 10 | 156 |

## 3. Dependency Graph Summary

- **TypeScript circular dependencies (`madge --circular` across 333 files):** **0 cycles**.
- **TS layering:** `shared` ← `mcp-host`, `shared` ← `core` ← `cli`, `shared` ← `browser`, `core` ← `evals`, `shared` ← `servers/office`, `shared` ← `servers/web`.
- **Rust workspace (`Cargo.toml`):** `fam-desktop` depends on `fam-platform`, `tokio`, `serde`, `thiserror`, `anyhow`; `fam-fs` depends on `tree-sitter*`, `ignore`, `glob`, `regex`, `trash`, `sha2`, `tokio`; `fam-sandbox` and `fam-tui` are standalone workspace members.

## 4. Top Complexity / Size Hotspots (> 400 LOC, excluding tests)

| File | Lines | Phase 1 Action |
|---|---:|---|
| `servers/fs/src/tools/edit.rs` | 1,231 | Split by edit operation (`edit`, `write`, `batch`, `trash`) |
| `packages/evals/src/v3/generator.ts` | 1,095 | Isolate/retain as V3 benchmark generator |
| `packages/evals/src/v3/runner.ts` | 962 | Split scoring/reporting/execution helpers |
| `servers/fs/src/tools/read.rs` | 946 | Split `read_file`, `grep`, `glob`, `repo_map` |
| `packages/browser/src/tools.ts` | 935 | Split tool schemas from handlers |
| `scripts/benchmark-25-tasks.ts` | 858 | Keep as baseline script |
| `packages/browser/src/anarc.ts` | 753 | Split socket transport from DOM/tab ops |
| `packages/core/src/loop/index.ts` | 741 | Refactor into explicit state machine (`T-P1-06`) |
| `servers/sandbox/src/tools.rs` | 700 | Split command runner, language runners, job table |
| `packages/cli/src/bin/fam.ts` | 629 | Split subcommands into `commands/*.ts` |
| `packages/cli/src/ui/session.ts` | 619 | Split IPC handler, slash commands, approval UI |
| `scripts/run-benchmark.ts` | 556 | Keep as benchmark script |
| `servers/office/src/server.ts` | 522 | Split tool registration from server wiring |
| `servers/office/src/tools/write/docx.ts` | 503 | Extract XML helper utilities |
| `crates/fam-tui/src/app.rs` | 502 | Split state, input handling, approval modal |
| `packages/core/src/adapters/ollama.ts` | 460 | Split stream parser and capability probe |
| `crates/fam-platform/src/linux.rs` | 436 | Split app discovery, window ops, sysinfo |
| `servers/fs/src/lib.rs` | 429 | Extract test suite to `tests/` |

## 5. TODO/FIXME & Dead-Code Candidates

- **TODO/FIXME/HACK count:** 11 occurrences across codebase, all in test fixtures, demo scripts, or `TODO` search strings (0 unresolved code `TODO`s).
- **Dead-code / hygiene candidates identified in P0:**
  - `packages/core/test/` contained stale compiled JS/d.ts artifacts (`mock-mistral-server.js`) — cleaned in P0.
  - `config/models.toml` still has `qwen3.5:4b` / `qwen2.5:1.5b` and will be updated per T-P0-05 bake-off.
  - Cloud adapters (`GeminiProviderAdapter`, `MistralProviderAdapter`) exist in `packages/core/src/providers/` and must be gated behind `--local-only` (H1, T-P0-06).

## 6. Hardware & Installed Ollama Models (Measured)

- **GPU:** NVIDIA GeForce RTX 4050 Laptop GPU — 6,141 MiB total VRAM (~5,228 MiB free).
- **Installed Ollama models:** `qwen3.5:4b` (3.3 GB), `qwen3.5:4b-32k` (3.3 GB), `qwen2.5-coder:7b` (4.7 GB), `qwen2.5:1.5b` (986 MB), `nomic-embed-text:latest` (274 MB), `llama3.1:8b` (4.9 GB — to be removed from defaults per D3).
