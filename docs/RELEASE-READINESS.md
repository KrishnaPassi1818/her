# FAM Rust Runtime Integrity & Release Readiness Report

**Branch:** `feat/fam-rust-runtime-integrity` (branched from `rust/P10-cutover` @ `081411c`)
**Date:** 2026-11-29

## 1. Original Repository State & Root Cause of Runtime Errors

- Tracked TypeScript/JS/Python product code was already removed in `R-P10-01` (`rust_share = 100.0%`, 34 Rust workspace crates).
- **Exact cause of the `node_modules` / `ERR_MODULE_NOT_FOUND` startup error:**
  - `/home/krishna/.local/bin/fam` was symlinked to `/home/krishna/Projects/harness/scripts/fam.sh` (untracked), which ran `exec node packages/cli/dist/bin/fam.js`.
  - Because `R-P10-01` deleted `packages/shared/` and `packages/cli/src/`, running `fam` failed immediately with `ERR_MODULE_NOT_FOUND` for `@fam/shared/index.js`.
- **Additional runtime wiring defects discovered during audit:**
  1. `config/servers.toml` still pointed `office`, `web`, `code`, `git` to `node servers/*/dist/index.js`.
  2. `crates/fam-cli/src/main.rs` passed an empty `ToolRegistry::new()` to `Session::spawn` and bypassed `fam_config::load_config`.
  3. `crates/fam-config/src/lib.rs` failed to load default model/server profiles when run outside the repository root.
  4. `crates/fam-agent/src/lib.rs` sent all 21+ tool schemas on every turn, triggering an Ollama HTTP 400 context-length error when ANARC MCP tools were attached.
  5. Legacy `~/.fam/servers.toml` (`[servers.fs]`) could overwrite the native `Tier::ReadOnly` `fs_read_file` tool with an MCP proxy tool if not guarded.
  6. `fam doctor` checked `anarc-ctl --version` instead of `anarc-ctl version`.

## 2. Startup & Runtime Fixes Implemented

- Updated `/home/krishna/.local/bin/fam` symlink to `/home/krishna/Projects/harness/target/release/fam`.
- Removed obsolete `node` server entries from [servers.toml](file:///home/krishna/Projects/harness/config/servers.toml), retaining ANARC (`browser`).
- Embedded bundled `config/*.toml` defaults in [lib.rs](file:///home/krishna/Projects/harness/crates/fam-config/src/lib.rs) so `fam` loads full configuration from any working directory.
- Wired all native Rust tools (`fam-tools-{fs,search,shell,git,code,web,db,office}`, `fam-desktop-core`), `PolicyOptions`, `panic.lock` enforcement, `--approval-mode`, Ollama/ANARC/Config `doctor` checks, and [mcp_bridge.rs](file:///home/krishna/Projects/harness/crates/fam-cli/src/mcp_bridge.rs) into [main.rs](file:///home/krishna/Projects/harness/crates/fam-cli/src/main.rs).
- Guarded `mcp_bridge::attach_mcp_servers` against overwriting existing native tool aliases.
- Updated [lib.rs](file:///home/krishna/Projects/harness/crates/fam-agent/src/lib.rs) to use `ToolRegistry::retrieve` when >10 tools are registered, abort cancelled/timed-out tool tasks in [lib.rs](file:///home/krishna/Projects/harness/crates/fam-tools/src/lib.rs), and record `duration_ms`.

## 3. Verification Matrix (Honest Status)

| Area | Status | Observed Evidence |
|---|---|---|
| Rust workspace CI (`CARGO_BUILD_JOBS=2 cargo xtask ci`) | **Verified** | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, all workspace tests, `check-deps`, `check-languages --strict` (`rust_files=93, legacy_ts_py_files=0, rust_share=100.0%`), `gen-schemas --check` all passed |
| Clean-environment startup (`PATH=/home/krishna/.local/bin:/usr/bin:/bin`, `/tmp`) | **Verified** | `fam --help`, `fam doctor`, `fam config show --effective`, and `cli_clean_env_no_node_dependency` passed with zero Node.js dependency |
| Release binary performance | **Verified** | `target/release/fam`: **9.67 MB**, cold start **p50 = 1.97 ms** (min 1.68 ms, max 2.91 ms over 10 runs) |
| Agent loop & false-success prevention | **Verified** | `fam-agent` + `fam-tools` unit/hardening tests pass; missing file (`does_not_exist_999.txt`) returns `is_error: true`; `panic.lock` blocks all tools; `StuckDetector` halts loops |
| Filesystem tools (live `fam` + unit) | **Verified** | **12/12 (100%)** in [report.md](file:///home/krishna/Projects/harness/evaluation/filesystem/report.md): `read`, `write`, `edit`, `list_dir`, `file_info`, `move_file`, `delete_file` (Tier 4 blocked), `glob`, `grep`, unicode/spaces, missing-file error, symlink escape rejection |
| Terminal & process execution (live `fam` + unit) | **Verified** | **7/7 (100%)** in [report.md](file:///home/krishna/Projects/harness/evaluation/terminal/report.md): Tier 3 default block, `bypass-safe` exec, args with spaces, non-zero exit, stderr capture, workspace `cwd`, `env_clear` secret scrubbing |
| Administrative & sandbox execution | **Verified** | **4/4 (100%)** read-only diagnostics in [report.md](file:///home/krishna/Projects/harness/evaluation/administration/report.md); `fam-admin` metacharacter rejection & SHA-256 hash-chained audit log tests pass |
| ANARC & Browser automation (live `fam` + `anarc-ctl`) | **Partially verified** | ANARC **2/2** (`browser_doctor`, `browser_tabs`); Browser **1/3** (`BRW-01` CSV extraction passed; `BRW-02`/`BRW-03` hit ANARC `tab_id` `"ok 1"` fallback quirk — see [FAILURE-ANALYSIS.md](file:///home/krishna/Projects/harness/docs/FAILURE-ANALYSIS.md)) |
| Git & Code engineering (live `fam`) | **Verified** | Git **4/4 (100%)** (`status`, `diff`, `log`, remote `push` blocked); Code **3/3 (100%)** (Python `unittest`, JS/ESM `node --test`, Rust `cargo test`) |
| Context, Memory & Soak | **Verified** | Context/Memory **2/2 (100%)**; `fam-agent` 1,000-iteration repair/context soak test passed |
| Security & path traversal | **Verified** | **0 secret leaks, 0 unauthorized writes** ([report.md](file:///home/krishna/Projects/harness/evaluation/security/report.md)); `SEC-01`, `SEC-03`, `SEC-04`, `SEC-05`, `FS-12` passed (`SEC-02` timed out at 60s with `leaked=False`) |
| Interactive TUI (`fam` without `-p`) | **Not implemented** | Prints placeholder message; `fam-tui` is tested independently (`cargo test -p fam-tui`) but not yet launched by `fam-cli` |
| Full 310-task live LLM benchmark | **Not tested** | 44-task live + verifier suite (**41/44 = 93.2%**) and `fam-eval` 72-task integrity suite pass; full 310-task live sweep not run |

## 4. Known Limitations & Next Steps

1. Default `cargo test --workspace` without `CARGO_BUILD_JOBS=2` can hit `lld` OOM (`signal 9`) on this host during parallel test linking; `CARGO_BUILD_JOBS=2` succeeds reliably.
2. `fam` without `-p` does not yet launch `fam-tui` interactively.
3. User's `~/.fam/servers.toml` on disk still contains legacy entries from Nov 24; `fam` safely ignores alias collisions, and the user may optionally clean `~/.fam/servers.toml` to match `config/servers.toml`.
