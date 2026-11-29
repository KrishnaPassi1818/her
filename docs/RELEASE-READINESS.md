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
| Release binary performance | **Verified** | `target/release/fam`: **9.7 MB**, cold start **p50 = 2.24 ms** (min 1.76 ms, max 2.82 ms over 10 runs) |
| Agent loop & false-success prevention | **Verified** | `fam-agent` + `fam-tools` unit/hardening tests pass; missing file (`does_not_exist_12345.txt`) returns `is_error: true` and honest error report; `panic.lock` blocks all tools and `StuckDetector` halts loops |
| Filesystem tools (live `fam` + unit) | **Verified** | Live `fs_write_file` created `hello.txt` (26 bytes verified); live `fs_read_file` read `Cargo.toml` lines 1-5 in `Default` mode (10 ms) |
| Terminal & process execution (live `fam` + unit) | **Verified** | Live `shell_run_command` blocked by Tier 3 in `Default` mode; executed `uname -s` (`exit_code: 0`, `stdout: "Linux\n"`, 12 ms) under `--approval-mode bypass-safe` |
| ANARC browser integration (live `fam` + `anarc-ctl`) | **Verified** | `fam doctor` reports `[PASS] ANARC: anarc-ctl 0.1.0`; live `fam -p` called `browser_tabs` via `anarc-ctl mcp` and listed 5 open tabs |
| Code engineering workflow (live `fam`) | **Verified** | Live `fam` in `/tmp/fam-smoke-code-git` read `calc.py` + `test_calc.py`, fixed `a - b` -> `a + b` via `fs_edit_file`, ran `python3 -m unittest test_calc.py` (`Ran 1 test ... OK`), independently verified |
| Security & path traversal | **Verified** | Live `fam` rejected `../../etc/passwd` (`validation error: invalid or unsafe relative path`); `fam-policy`, `fam-sandbox-core`, `fam-admin` unit tests pass |
| Interactive TUI (`fam` without `-p`) | **Not implemented** | Prints placeholder message; `fam-tui` is tested independently (`cargo test -p fam-tui`) but not yet launched by `fam-cli` |
| Full 310-task live LLM benchmark & multi-hour soak | **Not tested** | `fam-eval` 72-task integrity & `fam-agent` 1,000-iteration repair soak tests pass; full 310-task live Ollama sweep not run in this session |

## 4. Known Limitations & Next Steps

1. Default `cargo test --workspace` without `CARGO_BUILD_JOBS=2` can hit `lld` OOM (`signal 9`) on this host during parallel test linking; `CARGO_BUILD_JOBS=2` succeeds reliably.
2. `fam` without `-p` does not yet launch `fam-tui` interactively.
3. User's `~/.fam/servers.toml` on disk still contains legacy entries from Nov 24; `fam` safely ignores alias collisions, and the user may optionally clean `~/.fam/servers.toml` to match `config/servers.toml`.
