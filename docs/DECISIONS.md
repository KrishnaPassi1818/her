# Architecture Decision Records (ADRs)

## ADR-001: Initial Architecture Baseline and Repository Setup
- **Date**: 2026-11-22
- **Status**: Accepted
- **Context**: Setting up `fam`, a local-first CLI AI agent harness running on Linux (Omarchy / Arch-based, AMD Ryzen 7 7435HS, NVIDIA RTX 4050 6GB VRAM, 24GB RAM).
- **Decision**:
  1. Monorepo structure using `pnpm` workspaces for TypeScript packages and Cargo workspace for Rust MCP servers.
  2. Local models managed via Ollama (`qwen2.5:1.5b` on CPU for router/compactor, `qwen3.5:4b` on GPU for general worker [superseding initial llama3.1:8b per ADR-005], `qwen2.5-coder:7b` on GPU for coding generator, `nomic-embed-text` for vector embeddings).
  3. Cloud model via Gemini API (`@google/genai`) for complex planning, long-context work, and escalation.
  4. Core contracts frozen in `packages/shared`.
- **Consequences**:
  - GPU VRAM (6GB) requires strict serialization between GPU models: `qwen3.5:4b` and `qwen2.5-coder:7b` must never co-load in VRAM.
  - Router (`qwen2.5:1.5b`) is pinned to CPU (`num_gpu: 0`).

## ADR-002: Contracts Frozen v1
- **Date**: 2026-11-22
- **Status**: Accepted
- **Context**: T0.2 requirement to freeze contracts in `packages/shared` so parallel lanes (Lane A Core, Lane B Rust, Lane C Office/Web, Lane D CLI/DX, Lane E Prompts/Evals, Lane F MCP host) can build independently without contract drift.
- **Decision**:
  1. `Message` schema frozen with roles `system`, `user`, `assistant`, `tool`. Discriminator is `role`.
  2. `ToolCall` and `ToolResult` frozen with synthetic ID support (`callId`), execution error flags, and taint labels (`normal` vs `local_only`).
  3. `ToolDescriptor` frozen with namespaced name (`server.tool`), model-safe alias (`[a-zA-Z0-9_]{1,64}`), annotations (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`), and permission tiers (0-4).
  4. `ModelAdapter` interface frozen with `caps` flags (`tools`, `parallelTools`, `vision`, `jsonSchemaFormat`, `maxCtx`), async iterable streaming `chat(req, signal)`, token counting, and warm/unload hooks.
  5. Error taxonomy frozen with `FamError` base and typed subclasses: `ModelError`, `ToolValidationError`, `ToolExecError`, `PermissionDenied`, `PrivacyBlocked`, `BudgetExceeded`, `LoopDetected`.
  6. Shared logger with automatic secret redaction (Google API keys, OpenAI keys, GitHub tokens, Bearer tokens).
  7. Token estimator calibrated for local models and message framing overhead.
- **Consequences**:
  - Any future changes to `packages/shared` contracts within Phase 0-2 require an explicit ADR and must preserve backward compatibility.

## ADR-003: MCP Tool Naming, Alias Conventions, and Annotations Specification
- **Date**: 2026-11-22
- **Status**: Accepted
- **Context**: T0.9 requirement to establish rigid conventions for MCP tool discovery, namespacing, model-safe aliases, and execution annotations.
- **Decision**:
  1. **Canonical Naming**: Every MCP tool is identified internally by `<server_name>.<tool_name>`, where `<server_name>` matches the key in `config/servers.toml` and `<tool_name>` is the name returned by `tools/list`.
  2. **Model-Safe Aliases**: Small local models (Llama 3.1, Qwen 2.5) strictly require identifiers matching `^[a-zA-Z0-9_]{1,64}$`. Canonical names with dots (`.`) are mapped to aliases with underscores (`_`). If an alias collision occurs across servers, sequential suffixing (`_2`, `_3`) is deterministically applied and tracked in the MCP registry bridge.
  3. **Annotation Semantics**:
     - `readOnlyHint`: When true, signals to the Executor that calls may be scheduled concurrently in parallel batches (up to `maxParallelTools`, default 6). When false, the call requires sequential serialization.
     - `destructiveHint`: When true, flags an action that deletes or permanently overwrites state.
     - `idempotentHint`: When true, indicates that re-executing the call with identical arguments has no cumulative side-effects, enabling automatic retry on network/transport drops.
     - `openWorldHint`: When true, indicates the tool interacts with resources outside the local workspace.
  4. **Permission Tier Mapping**:
     - Tier 0: Read-only calls within workspace root (`readOnlyHint=true`, auto-approved).
     - Tier 1: Workspace modifications with auto-backup and undo capability (`fs.write_file`, `fs.apply_edit`).
     - Tier 2: Outside-workspace writes, overwrites of existing user documents, or file trash actions (requires approval prompt with preview).
     - Tier 3: Shell command execution, package installation, process control (`sandbox.run_command`, requires command preview approval).
     - Tier 4: Irreversible destructive operations (e.g. permanent deletion, `git push --force`, requires typed confirmation).
- **Consequences**:
  - The Executor and MCP host rely on these frozen conventions to enforce security and schedule parallel reads.

## ADR-004: TUI Architecture Redesign — Replacing Ink with Rust Ratatui
- **Date**: 2026-11-23
- **Status**: Accepted
- **Context**: The terminal user interface was originally implemented using `ink` (React for terminal in Node.js). While convenient for initial prototyping, Ink incurs heavy runtime overhead (V8 React reconciler, JSX layout calculations), displays visual flickering during high-speed token streaming, and introduces complex Node-specific terminal hook quirks. Replacing Ink with Rust `ratatui` (and `crossterm`) provides native double-buffering, flicker-free differential rendering, zero-allocation layout passes, robust terminal lifecycle handling, and decoupling of UI presentation from core agent loop execution.
- **Decision**:
  1. **New Rust Crate (`crates/fam-tui`)**: Built in the Cargo workspace with `ratatui 0.30` and `crossterm 0.29`. It implements the interactive terminal frontend (header, scrollable conversation history, tool calls, animated spinners, prompt input line with history, status bar with color-coded badges, and centered approval modal dialog).
  2. **Decoupled JSON Lines IPC Protocol**: Defines a strict bidirectional protocol between the TypeScript harness core and the Rust Ratatui frontend:
     - `ToTuiMessage`: `init`, `message`, `chunk`, `tool_call`, `tool_result`, `status`, `warning`, `approval_request`, `finish`, `error`, `clear`, `exit`.
     - `FromTuiMessage`: `user_input`, `approval_decision`, `interrupt`, `exit`.
  3. **Headless Harness & Bridge**: `@fam/cli` implements `SessionDriver` and `ratatui-bridge.ts`. In interactive mode, `fam` launches `fam-tui` (or `fam-tui` spawns `fam --headless`), streaming agent execution events over stdio. One-shot mode (`fam "prompt"`) executes directly in the terminal without full-screen mode.
  4. **Dependency Removal**: Removed `ink`, `ink-spinner`, `ink-text-input`, `ink-testing-library`, `react`, and `@types/react` from `@fam/cli`.
- **Consequences**:
  - The CLI package `@fam/cli` is now pure TypeScript with zero React dependencies.
  - Interactive terminal performance is vastly superior with zero flicker during token streaming and strict signal abort handling (`Esc` interrupt).
  - TUI can be tested independently in Rust using `ratatui::backend::TestBackend` and in TypeScript via the IPC session driver.

## ADR-005: Primary Local GPU Worker Migration from Llama 3.1 8B to Qwen 3.5 4B
- **Date**: 2026-11-24
- **Status**: Accepted
- **Context**: The primary local worker model was originally `llama3.1:8b`. While functional, running `llama3.1:8b` (4.9 GB weights) with an 8,192 context window pushed GPU VRAM consumption to ~4,011 MB and resulted in partial offloading (27/33 layers on GPU, 6 layers spilled to CPU) on the RTX 4050 6GB GPU. Migrating to `qwen3.5:4b` (`d8b0f5e9760c`, 3.1 GB weights) allows 100% GPU offloading with 4,096 context window, native function tool calling, vision support via clip projector, faster generation speeds (25.6+ tok/s), and zero CPU layer spill.
- **Decision**:
  1. Replace all footprints and configurations of `llama3.1:8b` with `qwen3.5:4b`.
  2. Set `qwen3.5:4b` as default assistant model in `config/default.toml`, `config/models.toml`, `config/routing.toml`, and user configuration `~/.fam/`.
  3. Context window calibrated to 4096 tokens (`numCtx = 4096`) with 100% GPU offload on llamacpp runner.
  4. Prompt profile migrated: `prompts/profiles/llama3.md` deleted and replaced with `prompts/profiles/qwen35.md`.
  5. Updated `fam doctor` diagnostic suite, model scheduler locks, context budgeter tables, test suites, and documentation across all packages.
- **Consequences**:
  - 100% GPU placement without CPU layer spill or thermal throttling.
  - Zero co-loading interference with `qwen2.5-coder:7b` as both cleanly fit under 6GB VRAM bounds when scheduled.
  - All test suites and prompt budget checks pass cleanly with new model defaults.

## ADR-006: Tool-Group Tags, Untrusted Taint Metadata, and Global Kill Switch
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: `docs/plan-tools.md` Phase 0 introduces OS control (`desktop`), privileged helpers (`admin`), and security foundations (`toolGroup` for progressive disclosure, taint tracking on untrusted outputs, and a global `pause_all` kill switch). Per Rule 10, additions to `packages/shared` require an ADR and must remain backward compatible.
- **Decision**:
  1. Add optional `toolGroup?: string` and `taintedOutput?: boolean` fields to `ToolDescriptorSchema` in `packages/shared/src/types/tool.ts`, and optional `toolGroup?: string` to `ServerConfigSchema` in `packages/shared/src/types/config.ts`.
  2. Propagate `toolGroup` and `taintedOutput` through `McpRegistryBridge` (`packages/mcp-host/src/registry.ts`) and support group-aware retrieval in `ToolRetriever`.
  3. Add taint state (`setTainted`, `isTainted`), `admin` no-auto-approve enforcement, and `pause_all` + panic lock file checking to `PermissionGate` (`packages/core/src/tools/permission.ts`).
- **Consequences**:
  - Existing `ToolDescriptor` and `ServerConfig` consumers continue working unchanged because all new fields are optional.
  - `admin` tools cannot be auto-approved by `-y` (`grantSession('*')`) or `approveAllTier2`.

## ADR-008: Provider Abstraction and Cloud Switching
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: `fam` currently supports local models via `OllamaAdapter` (`packages/core/src/adapters/ollama.ts`) and cloud models via `GeminiAdapter` (`packages/core/src/adapters/gemini.ts`), both implementing `ModelAdapter` (`packages/shared/src/types/adapter.ts`) and instantiated in `createAdapter()` (`packages/cli/src/ui/adapter-factory.ts`). To support Mistral API models alongside Ollama and Gemini with runtime/per-role/auto switching, we need a unified `ProviderAdapter` abstraction, canonical `provider:model` references, provider-neutral history translation, and cloud-aware context/privacy/budget controls.
- **Decision**:
  1. **Switching Scope (Q1)**: Support session-level mode switching (`local` | `mistral` | `auto`) and per-role model overrides (`assistant`, `coder`, `planner`, `router`) at turn boundaries.
  2. **Model Aliases (Q2)**: Use Mistral `-latest` aliases (`mistral-small-latest`, `mistral-large-latest`, `codestral-latest`, `devstral-latest`) in default config, rather than hardcoded versioned snapshots; verify available models at runtime via `listModels` / `fam doctor`.
  3. **HTTP Client (Q3)**: Implement the Mistral client as a thin `fetch`-based SSE/JSON client (`mistralClient.ts`) without adding an external vendor SDK, matching `OllamaAdapter` and retaining full control over streaming, retries, `Retry-After`, and redaction.
  4. **Embeddings (Q4)**: Keep embeddings strictly local (`nomic-embed-text`) so vector index dimensions and privacy guarantees remain invariant across chat provider switches.
  5. **Auto Escalation (Q5)**: In `auto` mode, start with local models and escalate to Mistral only when escalation rules trigger and `PrivacyGate` permits, with confirmation enabled by default.
  6. **Third Provider Peer (Q6)**: Keep Gemini as an equal peer behind `ProviderAdapter` alongside Ollama and Mistral.
  7. **Backward-Compatible Contracts**: Extend `packages/shared/src/types/` with `provider.ts` (`ModelRef`, `ProviderError`, `ModelCapabilities`, `ProviderAdapter`) while keeping existing `ModelAdapter` consumers compatible during Phase 1 migration.
- **Consequences**:
  - All providers share one contract test suite and one canonical message history format, making mid-session switching safe.
  - `ModelScheduler` GPU/CPU mutexes apply only to `kind: "local"` providers; cloud calls bypass VRAM locks.
  - `PrivacyGate` runs on the final translated payload for any `kind: "cloud"` provider, and `--local-only` disables all cloud adapters at startup.

## ADR-009: Local-Only Eval Enforcement (H1) & Qwen Model Stack Selection (D1–D3)
- **Date**: 2026-11-25
- **Status**: Accepted
- **Context**: `plan-parity-selfimprove.md` requires zero outbound LLM API calls in eval/improve modes (H1) and empirical selection of a local Qwen model stack fitting 6 GB VRAM (RTX 4050) without CPU spill (D1, H3).
- **Decision**:
  1. **H1 Network Guard**: Added `installLocalOnlyNetworkGuard()` in `packages/core/src/privacy/local-only-guard.ts` blocking `fetch` to known hosted LLM APIs (`generativelanguage.googleapis.com`, `api.mistral.ai`, `api.openai.com`, `api.anthropic.com`, etc.), enforced automatically in `fam eval` and `EvalRunner`.
  2. **Selected Qwen Stack**: Based on the 20-case bake-off (`docs/model-bakeoff.md`), use **`ollama:qwen3.5:4b`** as the single GPU model for all generative agent roles (100% tool-call JSON validity, 90% tool selection, 51.4 tok/s, 4,665 MiB VRAM, zero CPU spill at `num_ctx=8192`), **`ollama:qwen2.5:1.5b`** on CPU for routing/compaction, and **`nomic-embed-text`** for embeddings. `qwen2.5-coder:7b` was rejected (spills to CPU and 0% native Ollama tool-call validity); `llama3.1:8b` is excluded (D3).
- **Consequences**:
  - Zero VRAM swap thrashing during multi-role agent runs.
  - Any accidental cloud call in `--local-only` or eval mode throws `PrivacyBlocked`.

## ADR-010: Rust Migration Architecture, Decisions (D1–D13), and TypeScript Feature Freeze
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: `docs/plan-rust-migration.md` defines the complete migration of `fam` product code from TypeScript/Python to a single-binary Rust workspace (`fam`, plus isolated helper binaries such as `fam-admin` and sandbox/browser/desktop executors). Section 0.4 flags 13 architectural decisions (`D1`–`D13`) and Section 6 (`R-P0-07`) requires formalizing the TypeScript feature freeze.
- **Decision**:
  1. **D1 (Rust-only scope)**: All runtime/product code, tests, config schemas, migrations, `xtask` build/CI scripts, and fixture web servers (`axum`) are written in Rust. External programs launched or spoken to (`ollama`, Chromium/Firefox, LSP servers, `git`, `rg`, Tesseract, LibreOffice, Xvfb, system tools) and non-Rust eval fixture projects are exempt.
  2. **D2 (In-process tools)**: Built-in tools (`fs`, `search`, `shell`, `git`, `code`, `web`, `db`, `office`) run in-process behind a `Tool` trait; separate processes are used only for isolation-critical components (`sandbox`, `browser`, `desktop`, `fam-admin`) and third-party MCP servers.
  3. **D3 (Frontend ↔ core)**: `fam-tui` (`ratatui`) and `fam-agent` share one process via typed channels; `stream-json` event interface is retained for headless/scripting.
  4. **D4 (Browser automation)**: CDP client (`chromiumoxide`-style or thin `tokio-tungstenite` fallback) driving Chromium with ref-based accessibility/DOM snapshots.
  5. **D5 (Vector search)**: `rusqlite` + `sqlite-vec` or `usearch`/`tantivy`, decided by benchmark in Phase 2.
  6. **D6 (Git)**: `gix` for read operations; `git` binary behind sandbox for complex writes (`merge`/`rebase`/`bisect`).
  7. **D7 (Sandbox)**: Landlock + seccomp primary on Linux, `bwrap` fallback, `cap-std` for capability-based FS access, cgroup v2 limits for evals.
  8. **D8 (Allocator)**: Benchmark `mimalloc` vs system allocator in Phase 9; adopt only if measured RSS/latency wins.
  9. **D9 (Data migration)**: Ship `fam migrate` to import legacy sessions, memory DB, configs, and traces.
  10. **D10 (Toolchain)**: Pin latest stable Rust in `rust-toolchain.toml`, edition 2024.
  11. **D11 (TypeScript Feature Freeze)**: **TypeScript code receives bug fixes only** until P10 cutover. New features not yet built are implemented natively in Rust. TS remains runnable until P10.
  12. **D12 (Platform scope)**: Linux first (CI + evals); macOS/Windows compile via `cfg` and feature flags.
  13. **D13 (Panic strategy)**: `panic = "unwind"` in release for core so tool panics are isolated via task boundaries/`catch_unwind`; `abort` only in helper binaries.
- **Consequences**:
  - Phase 0 (`rust/P0-audit-oracle`) establishes the complete inventory, contract schemas, golden transcripts, tool/data oracles, and TS baselines before Rust workspace construction begins in Phase 1.

## ADR-011: Rust Workspace Layout, In-Process Tools (D2), Error Taxonomy, and Concurrency Model (`R-P1-10`)
- **Date**: 2026-11-27
- **Status**: Accepted
- **Context**: Phase 1 (`rust/P1-foundation`) establishes the multi-crate Rust workspace (`fam-types`, `fam-config`, `fam-trace`, `fam-sys`, `fam-testkit`, `xtask`) and sets architectural invariants for Phases 2–10.
- **Decision**:
  1. **Workspace Layout & Dependency Edges**: `fam-types` is the leaf contract crate (`edition = "2024"`, `#![forbid(unsafe_code)]`, strict clippy lints denying `unwrap_used`, `expect_used`, `panic`, `indexing_slicing`). `xtask check-deps` enforces allowed dependency edges.
  2. **In-Process Tools (D2)**: Built-in domain tools implement `Tool` in-process behind a single execution pipeline (`parse -> validate -> repair -> policy -> checkpoint -> timeout/panic-isolated exec -> truncate/blobify -> trace`). Separate processes are reserved for isolation-critical executors (`fam-sandbox`, `fam-browser`, `fam-desktop`, `fam-admin`) and third-party MCP servers.
  3. **Error Taxonomy**: Every library crate defines typed errors with `thiserror` and maps to `fam_types::FamError { code, retryable, user_message, detail }` at module/session boundaries. `anyhow` is restricted to binary entrypoints (`xtask`, `fam-cli`).
  4. **Concurrency Model**: `tokio` multi-thread runtime with bounded `mpsc` channels for backpressure, `JoinSet` + `CancellationToken` for structured cancellation, and `panic = "unwind"` in release so panicking tool tasks are isolated without crashing the session.
- **Consequences**:
  - Zero panics in non-test code paths (enforced by workspace lints).
  - Tool dispatch avoids JSON-RPC serialization overhead for in-process tools while preserving MCP compatibility for external extensions.

## ADR-012: Rebase of Automation Hardening Plan (AX-0..AX-8) onto Rust-Only Workspace
- **Date**: 2026-12-12
- **Status**: Accepted
- **Context**: The `AX-0..AX-8` automation hardening and precision test suite plan was drafted against `main` (`7fe06e9`, hybrid TypeScript + Rust servers), whereas the active development branch `feat/fam-rust-runtime-integrity` (`29b3587`) is post-`rust/P10-cutover` (100% Rust product code per ADR-010, 35 Cargo workspace members, no `packages/*`).
- **Decision**:
  1. Rebase all TypeScript-targeted tasks onto their Rust workspace equivalents:
     - Policy & permission matrix (`packages/core/src/tools/permission.ts`) → `crates/fam-policy`, `crates/fam-config`, `crates/fam-tools`, `crates/fam-cli`.
     - Browser adapter (`packages/browser`) → `crates/fam-browser`, `crates/fam-cli/src/mcp_bridge.rs`, `config/servers.toml`.
     - Desktop / `fam-system` server (`servers/system`) → consolidate and expand existing `servers/desktop` + `crates/fam-desktop` (`fam-desktop-core`) + `crates/fam-platform` (`LinuxBackend`, `MockBackend`) while keeping `servers/desktop` MCP server + native in-process tools in `fam-cli` (no duplicate parallel desktop crate).
     - Test harness & E2E (`vitest`, `ScriptedAdapter`) → Rust integration tests in `fam-testkit`, `fam-eval`, `fam-agent`, `fam-policy`, `fam-tools`, `fam-cli` and `cargo test` / `cargo xtask`.
     - Local fixture web server (`scripts/fixture-server.ts`) → expand `crates/fam-eval`'s `axum` fixture router (preserving `xtask check-languages --strict` 100% Rust product compliance).
  2. Maintain strict Rust lints (`unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `indexing_slicing = "deny"`, `#![forbid(unsafe_code)]` outside `fam-sys`).
- **Consequences**:
  - All automation, policy, sandbox, desktop, browser, and eval improvements ship natively in the single Rust workspace and `fam` binary without reintroducing Node.js runtime dependencies.

## ADR-013 (D1): Canonical Browser Surface via ANARC MCP Primitives
- **Date**: 2026-12-12
- **Status**: Accepted
- **Context**: Legacy `packages/browser` exposed ~35 semantic `browser_*` tools alongside ANARC's 9 primitive MCP tools (`see`, `do`, `read`, `find`, `tabs`, `tab`, `upload`, `doctor`, `shot`), causing tool-selection noise and policy table drift (G6). On `feat/fam-rust-runtime-integrity`, ANARC `anarc-ctl mcp` is the live browser MCP server, while `config/policy.toml` retains obsolete `browser_get_dom`/`browser_execute_script` entries and `config/servers.toml` hardcodes `/home/krishna/anarc/target/release/anarc-ctl` (G5).
- **Decision**:
  1. Adopt the 9 ANARC MCP primitive tools (`browser_see`, `browser_do`, `browser_read`, `browser_find`, `browser_tabs`, `browser_tab`, `browser_upload`, `browser_doctor`, `browser_shot`) as the sole canonical browser surface exposed to models.
  2. Remove obsolete `browser_get_dom` / `browser_execute_script` entries from `config/policy.toml` and map all 9 canonical `browser_*` tools explicitly.
  3. Resolve `anarc-ctl` dynamically in `fam-config` / `fam-cli` / `mcp_bridge`: `FAM_ANARC_CTL` env → configured `servers.browser.command` (when non-empty and not `"anarc-ctl"`) → `PATH` lookup (`anarc-ctl`). Change committed `config/servers.toml` default from hardcoded `/home/krishna/...` to `"anarc-ctl"`.
  4. Enforce bounded output truncation and post-action snapshot hints in `mcp_bridge` / `fam-browser` so small models observe post-condition URL/title/state without extra calls.
- **Consequences**:
  - Zero duplicate browser tool schemas in context; portable config across developer machines and CI.

## ADR-014 (D2): Desktop Input & Window Backend on Wayland/Hyprland (with X11 CI Fallback)
- **Date**: 2026-12-12
- **Status**: Accepted
- **Context**: Host verification confirmed `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=Hyprland` (`Hyprland 0.57.2`), with `hyprctl`, `wtype`, `grim`, `wl-copy`, `wl-paste`, `notify-send`, `xdg-open`, `gtk-launch` installed (`ydotool`, `xdotool`, `Xvfb` absent). `fam-platform::PlatformBackend` currently stubs `screenshot`, `input`, and `ui_tree` as `Unsupported`, and `fam-desktop` / `servers/desktop` lack window focus/close, input, clipboard, notify, process, and wait tools.
- **Decision**:
  1. Target **Hyprland/Wayland** as primary Linux desktop backend: `hyprctl` (`clients -j`, `activewindow -j`, `dispatch focuswindow/closewindow`), `wtype` for keyboard text/chords, `ydotool` (optional, when available) for pointer clicks, `grim` for screenshots, `wl-copy`/`wl-paste` for clipboard, and `notify-send` for desktop notifications.
  2. Support **X11 fallback** (`xdotool`/`wmctrl`/`import` or `xclip`) when `DISPLAY` is set without Wayland/Hyprland (used by Xvfb in CI).
  3. Keep macOS (`#[cfg(target_os = "macos")]`) and Windows (`#[cfg(target_os = "windows")]`) backends stubbed with `PlatformError::Unsupported` behind `PlatformBackend`.
  4. Gate live GUI desktop tests (`@desktop-live`) behind `FAM_LIVE_DESKTOP=1` so default test runs use `MockBackend` (or headless Xvfb in CI) without spawning windows on the user's desktop.
- **Consequences**:
  - Deterministic unit/L4 tests run headless via `MockBackend`/Xvfb; real Hyprland workflows are testable on demand with `FAM_LIVE_DESKTOP=1`.

## ADR-015 (D3): Sandbox Isolation Mode & Process-Group Containment
- **Date**: 2026-12-12
- **Status**: Accepted
- **Context**: `servers/sandbox/src/tools.rs` spawns `bash -c` directly with no env scrub, process-group kill, output cap, or `cwd` confinement, while `crates/fam-sandbox` (`run_sandboxed`) scrubs env and caps output but does not spawn/kill process groups or invoke `bwrap` (G2). `bwrap` is installed on the host (`/usr/bin/bwrap`).
- **Decision**:
  1. Make `bwrap` isolation **optional behind a backend mode** (`--unshare-net` by default, `--ro-bind /usr /usr` etc., `--bind <workspace> <workspace>`), falling back to host-scrubbed execution when `bwrap` is unavailable (e.g., restricted container CI), and **always emit `sandbox_mode`: `"bwrap"` or `"unconfined"`** in sandbox tool results.
  2. In both modes, enforce: own process group (`setpgid` / `process_group(0)` in `fam-sys` or `CommandExt`) with `SIGTERM` → 2s grace → `SIGKILL` to the negative PGID on timeout, `kill_on_drop(true)`, stdout/stderr byte cap with `truncated` flag, allowlist env scrubbing (never inheriting `*_KEY`, `*_TOKEN`, `*SECRET*`, `GEMINI_*`, `MISTRAL_*`), canonicalized `cwd` root confinement, and tracked-PID registry for `terminate_process`.
- **Consequences**:
  - No background orphan processes survive timeouts; traces and tool outputs honestly report whether namespace isolation was active.

## ADR-016 (D4): Write-Root Policy & Fail-Closed Unknown Tool Tiers
- **Date**: 2026-12-12
- **Status**: Accepted
- **Context**: `PermissionGate` ignores `PolicyConfig.tool_tier_overrides` (G3), `mcp_bridge::infer_mcp_tier` falls back to Tier 2 instead of Tier 3, `servers/fs/src/confinement.rs` auto-authorizes all of `$HOME` for both reads and writes (G4), and `batch_operations` lacks per-sub-operation gating.
- **Decision**:
  1. **Fail closed**: Wire `PolicyConfig.tool_tier_overrides` into `PermissionGate`. Any tool not explicitly configured in `config/policy.toml` (or `PolicyOptions::tool_tier_overrides`) resolves to `Tier::ShellControl` (Tier 3) and emits a `policy.unknown_tool` trace event.
  2. **Write-root vs read-root split**: Keep configured read roots readable (Tier 0), but confine writes/deletes to `WorkspaceRoot` plus explicit `FAM_WRITE_ROOTS`; operations outside write roots escalate by at least one tier (or fail confinement in strict workspace-only servers).
  3. **Per-sub-operation gating**: `batch_operations` evaluates permission tiers and path roots for every sub-operation before executing any mutation.
- **Consequences**:
  - New or misnamed tools cannot silently run at Tier 0/1/2; an automated L2/L3 test verifies every registered tool has an explicit policy tier.








