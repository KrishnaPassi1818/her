# AX Baseline & Environment Verification

**Branch**: `feat/fam-rust-runtime-integrity` · **HEAD**: `29b3587` · **Date**: 2026-12-12  
**Context**: Rebased onto the post-P10 Rust-only workspace (35 workspace members in `Cargo.toml`; legacy TypeScript `packages/*` removed in `rust/P10-cutover`).

---

## 1. Build, CI & Test Baseline (AX-0.1)

| Check | Command | Result |
|---|---|---|
| Workspace build | `cargo build --workspace` | Passed (exit 0) |
| Workspace unit + integration tests | `CARGO_BUILD_JOBS=2 cargo test --workspace` | **76 test binaries/suites, 99 passed, 0 failed, 0 ignored** |
| Workspace CI gate | `CARGO_BUILD_JOBS=2 cargo xtask ci` | `xtask ci: ALL CHECKS PASSED` |
| Formatting | `cargo fmt --all -- --check` | Passed |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | Passed (note: `Cargo.toml` manifest emits workspace unused-dependency/lint-inheritance warnings) |
| Dependency edges | `cargo xtask check-deps` | `check-deps: boundary edges valid` |
| Language gate | `cargo xtask check-languages --strict` | `rust_files=93, legacy_ts_py_files=0, rust_share=100.0%` |
| JSON schemas | `cargo xtask gen-schemas --check` | `schemas: verified (/home/krishna/Projects/harness/schemas)` |

---

## 2. Environment & `fam doctor` (AX-0.2)

### `fam doctor` Output
```text
[PASS] OS: linux (x86_64)
[PASS] Config: loaded (default_model=ollama:qwen3.5:4b, 5 model profiles)
[PASS] Ollama: connected at http://127.0.0.1:11434 (1 models)
[PASS] Git: git version 2.56.1
[PASS] LibreOffice: LibreOffice 26.8.3.1 680(Build:1)
[PASS] Bubblewrap: available
[PASS] ANARC: anarc-ctl 0.1.0
```

### Desktop & CLI Tool Probes
- **Session**: `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=Hyprland` (`Hyprland 0.57.2`)
- **Installed**:
  - `hyprctl` (`/usr/bin/hyprctl`)
  - `wtype` (`/usr/bin/wtype`)
  - `grim` (`/usr/bin/grim`)
  - `slurp` (`/usr/bin/slurp`)
  - `wl-copy` (`/usr/bin/wl-copy`), `wl-paste` (`/usr/bin/wl-paste`)
  - `notify-send` (`/usr/bin/notify-send`)
  - `xdg-open` (`/usr/bin/xdg-open`), `gtk-launch` (`/usr/bin/gtk-launch`)
  - `xterm` (`/usr/bin/xterm`), `jq` (`/usr/bin/jq`), `bwrap` (`/usr/bin/bwrap`)
  - `anarc-ctl` (`/home/krishna/.local/bin/anarc-ctl` and `/home/krishna/anarc/target/release/anarc-ctl`)
  - `ollama` (`/usr/local/bin/ollama`)
- **Not installed**: `ydotool`, `xdotool`, `Xvfb`, `weston`
- **Ollama models (`ollama list`)**: `qwen3.5:4b` (`d8b0f5e9760c`, 3.3 GB). Note: `qwen2.5-coder:7b`, `qwen2.5:1.5b`, and `nomic-embed-text` are configured in `config/models.toml` but not currently listed by `ollama list`.
- **ANARC MCP `tools/list`**: Captured to `docs/integration/anarc-tools-list.json` — 9 tools: `see`, `do`, `read`, `find`, `tabs`, `tab`, `upload`, `doctor`, `shot`.

---

## 3. Re-Verification of Audit Findings G1–G10

| ID | Original Finding (against `7fe06e9` / `main`) | Status on `feat/fam-rust-runtime-integrity` (`29b3587`) | Observed Evidence |
|---|---|---|---|
| **G1** | No application-launching capability exists (`system` server missing). | **Confirmed (Partial in Rust)** | `servers/desktop` (`apps_list`, `apps_search`, `app_open`, `open_url`, `windows_list`, `system_info`) and `crates/fam-desktop` exist, **but** `fam-cli` `build_tool_registry` only wires `desktop.windows_list`, `servers/desktop` is not in `config/servers.toml`, `LinuxBackend::screenshot`/`input`/`ui_tree` return `PlatformError::Unsupported`, and `focus_window`, `close_window`, `type_text`, `press_keys`, `mouse_click`, `clipboard_read/write`, `notify`, `list_processes`, `kill_process`, `wait_for`, `open_path` are missing. |
| **G2** | Sandbox is not a sandbox (`bash -c` with timeout only). | **Confirmed** | `servers/sandbox/src/tools.rs` spawns `Command::new("bash").arg("-c")` with arbitrary `cwd`, no process-group kill, no env scrub, no output cap, no `bwrap`. `crates/fam-sandbox/src/lib.rs` (`run_sandboxed`) scrubs env and caps output (32 KB) and sets `kill_on_drop(true)`, **but** does not invoke `bwrap`, does not create/kill a process group (`setpgid`), and does not emit `sandbox_mode`. |
| **G3** | `config/policy.toml` tier table incomplete/wrong; verify unknown-tool fail-closed. | **Confirmed (Deeper defect)** | `PolicyConfig.tool_tier_overrides` is parsed in `fam-config` **but never passed to `PolicyOptions` or `PermissionGate`**. `config/policy.toml` still lists legacy TS tool names (`fs.trash`, `browser_execute_script`, etc.) rather than live Rust/MCP aliases (`fs_delete_file`, `shell_run_command`, `browser_*`). `mcp_bridge.rs::infer_mcp_tier` defaults unknown MCP tools to `Tier::PromptWrite` (Tier 2) instead of fail-closed Tier 3. |
| **G4** | Authorized roots too broad (`$HOME`, `Downloads`, `Documents`, `Desktop`). | **Confirmed in `servers/fs`; Tighter in `fam-tools-fs`** | `crates/fam-tools-fs` uses `cap-std` `WorkspaceRoot` confined to `cwd`, which is tight, **but** `servers/fs/src/confinement.rs` still auto-authorizes `$HOME`, `Downloads`, `Documents`, `Desktop`, and `PermissionGate` has no write-root vs read-root separation or `FAM_WRITE_ROOTS` escalation. |
| **G5** | Hardcoded `/home/krishna/anarc/target/release/anarc-ctl` in `config/servers.toml`. | **Confirmed** | `config/servers.toml:9` has `command = "/home/krishna/anarc/target/release/anarc-ctl"`, while `anarc-ctl` is also on `PATH` (`/home/krishna/.local/bin/anarc-ctl`). |
| **G6** | Two overlapping browser tool vocabularies. | **Updated (Resolved on Rust branch; policy cleanup needed)** | `packages/browser` was removed in `rust/P10-cutover`. Live MCP exposes ANARC's 9 primitives (`browser_{see,do,read,find,tabs,tab,upload,doctor,shot}`). `config/policy.toml` still carries 20+ obsolete `browser_get_dom`-style entries. |
| **G7** | No deterministic end-to-end layer / no local web fixture. | **Confirmed (Partial scaffold)** | `fam-testkit` (`MockProvider`, `MockOllamaServer`, `TempWorkspace`) and `fam-eval` (`build_fixture_router` with 4 routes) exist, **but** there is no scripted `Provider` E2E harness driving `Session` + `PermissionGate` + real tools, and the `axum` fixture site lacks interactive form/login/table/dynamic/infinite/shadow/iframe/download/upload/inject routes. |
| **G8** | Eval coverage holes & missing state verifiers. | **Confirmed** | `crates/fam-eval` only has `load_splits`, `load_all_tasks`, and `verify_protected_hashes`. Missing verifiers (`file_absent`, `file_hash`, `dir_tree_equals`, `process_running`, `window_present`, `http_request_logged`, `clipboard_equals`, `trash_contains`, `backup_exists`, `no_unapproved_side_effect`) and missing `desktop_apps` / `web_fixture` domains. |
| **G9** | Tracked `__pycache__/*.pyc` and compiled `*.js/.d.ts/.map`. | **Confirmed** | `git ls-files` shows 14 tracked build/bytecode files: 10 `.pyc` files under `test-projects/**/__pycache__/` and 4 compiled files under `evals/fixtures/web/server.{js,js.map,d.ts,d.ts.map}`. |
| **G10** | No CI workflow file found. | **Corrected (Present, needs L2–L4 automation)** | `.github/workflows/rust-ci.yml` exists (`fmt`, `clippy`, `nextest`, `xtask`, `miri`, `cross-platform`), **but** only triggers on `main` and `rust/**` pushes and does not include a dedicated L0–L4 automation/Xvfb workflow (`.github/workflows/ci.yml`). |
