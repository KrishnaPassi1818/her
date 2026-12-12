# Known Issues & Gap Register (P0)

**Date:** 2026-12-12  
**Scope:** Verified against current Rust source (`86d8a1f`) and `/home/krishna/Downloads/fam_audit.md`

---

## KI-01 — Shell command-prefix allowlist bypass (High)
- **Affected paths:** `crates/fam-policy/src/lib.rs` (`PermissionGate::check`, lines 348–361), `crates/fam-tools-shell/src/lib.rs` (`RunCommandTool::call`, lines 76–81), `servers/sandbox/src/tools.rs` (`execute_run_command`, line 306), `config/policy.toml` (`commandPrefixAllowlist`).
- **Reproduction:** With `"git status"` in `commandPrefixAllowlist`, `PermissionGate::check("shell_run_command", Tier::ShellControl, Some("git status && id"))` returns `granted: true` because `trimmed.starts_with(p)` matches string prefixes, and the command is then executed via `sh -c` / `bash -c`.
- **Impact:** Any allowed command prefix can be chained with shell metacharacters (`&&`, `;`, `|`, `` ` ``, `$()`) to execute arbitrary commands in the sandbox without prompting.
- **Proposed correction:** Replace prefix matching with argv parsing and shell-metacharacter rejection by default; separate structured argv command execution from explicit high-risk shell-script execution (`PermissionGate` + `RunCommandTool` + `servers/sandbox`).
- **Regression test:** Policy & executor security tests verifying `"git status && id"`, `"git status; rm -rf"`, `"cargo test | cat"`, and `"git status $(whoami)"` do NOT auto-approve.

## KI-02 — Over-broad default filesystem read roots in `servers/fs` (High)
- **Affected path:** `servers/fs/src/confinement.rs` (`Confinement::with_authorized_roots`, lines 44–63).
- **Reproduction:** Calling `Confinement::new(workspace)` when `HOME` is set automatically appends `$HOME`, `$HOME/Downloads`, `$HOME/Documents`, and `$HOME/Desktop` to `authorized_roots`.
- **Impact:** Violates least privilege (`fam_audit.md` §1.3.2 & §4.2): MCP `fs` read tools can read arbitrary user files across `$HOME` without explicit configuration.
- **Proposed correction:** Default `authorized_roots` to the configured workspace root only; require explicit configuration (`FAM_AUTHORIZED_ROOTS` / `AANYA_READ_ROOTS` or config) for additional roots.
- **Regression test:** Unit/integration test confirming `Confinement::new(&ws)` denies reading a file placed in a temp `$HOME` directory outside `ws`.

## KI-03 — MCP cancellation not propagated (High)
- **Affected paths:** `crates/fam-mcp/src/lib.rs` (`McpStdioClient::call_tool`, lines 170–184), `crates/fam-cli/src/mcp_bridge.rs` (`McpProxyTool::call`, lines 28–38).
- **Reproduction:** `McpProxyTool::call(&self, _ctx: ToolCtx, ...)` ignores `ctx.cancel`; `McpStdioClient::call_tool` awaits `read_response()` with no `CancellationToken` `tokio::select!` and sends no `notifications/cancelled`.
- **Impact:** Cancelling an agent turn or tool call leaves MCP stdio calls running until the 30s timeout or server exit, blocking or leaking work.
- **Proposed correction:** Pass `CancellationToken` into `McpStdioClient::call_tool`, race response reading against `cancel.cancelled()`, send MCP `notifications/cancelled` (or recycle transport on abort), and return `ToolError::Cancelled`.
- **Regression test:** Integration test against a slow/hanging MCP fixture server proving cancellation resolves promptly (<250ms) and terminates/cleans up the pending call.

## KI-04 — Process sandbox & `RunCommandTool` ignore `ToolCtx.cancel` and leave `allowed_roots` empty (High)
- **Affected paths:** `crates/fam-tools-shell/src/lib.rs` (`RunCommandTool::call`, lines 64–83), `crates/fam-sandbox/src/lib.rs` (`run_sandboxed`, lines 460–523).
- **Reproduction:** `RunCommandTool::call` ignores `_ctx` and builds `SandboxProfile { timeout_ms: args.timeout_ms, ..Default::default() }` (`allowed_roots` empty). `run_sandboxed` has no `CancellationToken` parameter.
- **Impact:** Mid-execution cancellation cannot terminate the spawned process group early, and `SandboxProfile` relies solely on `cwd` passed by caller without root-list enforcement.
- **Proposed correction:** Add `cancel: CancellationToken` to `run_sandboxed` (terminating PGID via `SIGTERM -> SIGKILL` on cancellation) and populate `allowed_roots` from `WorkspaceRoot`.
- **Regression test:** Async test spawning `sleep 30`, cancelling token after 50ms, verifying `Cancelled` error and zero surviving child/grandchild processes.

## KI-05 — `fam-tui` uses `sh -c` for `--backend-cmd` and is unwired from `fam-cli` (Medium)
- **Affected paths:** `crates/fam-tui/src/main.rs` (lines 58–60), `crates/fam-cli/src/main.rs` (lines 706–710).
- **Reproduction:** Running `fam` without `-p` prints a stub message; running `fam-tui --backend-cmd "..."` invokes `Command::new("sh").arg("-c")`.
- **Impact:** Interactive CLI mode is non-functional from `fam`, and `--backend-cmd` introduces shell-string execution.
- **Proposed correction:** Replace `--backend-cmd` shell string with direct program + argv (or structured in-process IPC) and wire `aanya` interactive mode to `fam-tui`.
- **Regression test:** CLI/TUI integration test launching interactive/stdio IPC without invoking a shell.

## KI-06 — `OllamaProvider` missing explicit thinking-mode control and tool-call message history mapping (Medium)
- **Affected path:** `crates/fam-provider/src/ollama.rs` (`OllamaChatPayload`, `OllamaRespMessage`, `map_messages`).
- **Reproduction:** `OllamaChatPayload` omits `think`, `OllamaRespMessage` omits `thinking`, and `map_messages` omits `tool_calls` on `Assistant` and `tool_name` on `Tool` messages.
- **Impact:** `Qwen3.5:4b` thinking mode cannot be explicitly configured/separated from visible output, and multi-turn tool-call history loses structured role metadata.
- **Proposed correction:** Support configurable `think` option, parse/suppress `thinking` chunks separately from `content` (never leaking private reasoning into final user output), and serialize `tool_calls`/`tool_name` properly.
- **Regression test:** Mock Ollama streaming tests for `thinking` + `content` + `tool_calls` separation and multi-turn tool-call serialization.

## KI-07 — Trace schema & CLI verbosity flags incomplete (`--verbose`, `--debug`, `--quiet`, `--no-log`) (Medium)
- **Affected paths:** `crates/fam-trace/src/lib.rs` (line 116), `crates/fam-cli/src/main.rs` (lines 60–148).
- **Reproduction:** `JsonlTracer::emit` hardcodes `"1970-01-01T00:00:00.000Z"` and lacks `step_id`, `tool_name`, `duration_ms`, `status`, `retry_count`, `correlation_id`; CLI lacks `--quiet`, `--verbose`, `--debug`, `--no-log`, positional prompt, `tools list`, and `bench run`.
- **Impact:** Fails `fam_audit.md` §8 (real-time verbose operational trace) and §9.1 (canonical CLI UX).
- **Proposed correction:** Add real UTC timestamps, structured trace fields, `--quiet`/`--verbose`/`--debug`/`--no-log` modes, positional prompt, `tools list`, and `bench run`.
- **Regression test:** CLI + trace unit/integration tests verifying verbosity levels, redaction, and `--no-log` suppression (while retaining required security audit records).

## KI-08 — Missing `thirtyfour` WebDriver browser adapters for Chromium/Chrome/Brave (Medium)
- **Affected path:** `crates/fam-browser/src/lib.rs`.
- **Reproduction:** Host has `/usr/bin/chromium`, `/usr/bin/brave`, and `/usr/bin/chromedriver`, while `anarc-ctl` is absent; `fam-browser` only implements CDP probe and ANARC MCP helpers.
- **Impact:** Live browser automation cannot run on Chromium/Brave via WebDriver without `anarc-ctl`.
- **Proposed correction:** Add browser-provider abstraction supporting `thirtyfour` WebDriver (Chromium/Chrome/Brave with dedicated isolated automation profiles) alongside the ANARC MCP adapter, with full capability detection in `doctor` and tests against `FixtureServer`.
- **Regression test:** Integration tests against `FixtureServer` using `chromedriver` + headless Chromium/Brave (when installed) and mocked/capability-gated fallback.

## KI-09 — Missing Email workflow tools and controlled test mailbox suite (Medium)
- **Affected path:** Workspace tool registry (`crates/fam-cli`, `crates/fam-tools`).
- **Reproduction:** No `email.list`, `email.get`, `email.summarize`, `email.create_draft`, or `email.send` tools exist.
- **Impact:** Fails `fam_audit.md` §4.6–4.7 and benchmark tasks M05 / H04.
- **Proposed correction:** Implement a dedicated email crate/provider abstraction (supporting a deterministic local test mailbox fixture/IMAP-SMTP test adapter) with Tier-3 approval gating on `email.send`.
- **Regression test:** Unit + integration tests proving deterministic top-5 sorting, draft creation without sending, Tier-3 approval gate on `email.send`, and provider sent-state verification.

## KI-10 — AX-7 holdout filesystem gaps & missing 30-task `fam_audit.md` benchmark suite (Medium)
- **Affected paths:** `crates/fam-tools-fs/src/lib.rs`, `crates/fam-sandbox/src/lib.rs`, `crates/fam-eval/`, `docs/benchmarks/`.
- **Reproduction:** `docs/engineering/AX_FINAL_REPORT.md` §3 notes `FSX-20` text refusal vs `PermissionDenied`, `FSX-16` symlink escape returning non-`PermissionDenied`, and `FSX-14` lacking `fs_undo`. Additionally, `fam_audit.md` §13–14 defines 30 tasks (`E01–E10`, `M01–M10`, `H01–H10`) + 6 holdouts with weighted 6-dimension scoring and per-task reports under `docs/benchmarks/`.
- **Impact:** Existing AX suite passes 64 tasks partially on val/holdout; Aanya 30-task benchmark gates cannot yet be evaluated.
- **Proposed correction:** Fix the 3 `fam-tools-fs`/`fam-sandbox` gaps and build the 30-task + 6-holdout Aanya benchmark suite, failure-injection runner, and `docs/benchmarks/` reporting.
- **Regression test:** Unit/eval tests for symlink `PermissionDenied`, `fs_undo`, safe refusal, and the 30+6 benchmark suite.

## KI-11 — Canonical `fam` -> `aanya` rename & Cargo hygiene (Low)
- **Affected paths:** Workspace-wide (`Cargo.toml`, `crates/*`, `servers/*`, `config/*`, `docs/*`, `scripts/*`, `.github/workflows/*`).
- **Reproduction:** Binary is `fam`, crates are `fam-*`, config is `~/.fam`, remote is `KrishnaPassi1818/fam`; `cargo clippy` emits unused dependency and missing `[lints]` warnings; `Cargo.lock` has 1 uncommitted hunk.
- **Impact:** Violates `fam_audit.md` §10 and §15.
- **Proposed correction:** Execute controlled `fam` -> `aanya` rename (keeping optional `fam` compatibility alias and `~/.fam` -> `~/.aanya` migration), clean unused dependencies and `edition = "2021"` lints inheritance, and keep docs strictly synced with verified code.
- **Regression test:** `cargo xtask ci`, clean-install `aanya` smoke test, config migration test, and repo-wide `fam` reference audit.
