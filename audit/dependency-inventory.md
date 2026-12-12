# Dependency & Rust Completeness Inventory

## Workspace Baseline Checks (Observed)

- `cargo check --workspace --all-targets`: **PASS** (0 errors)
- `cargo fmt --all -- --check`: **PASS**
- `cargo clippy --workspace --all-targets -- -D warnings`: **PASS**
- `cargo test --workspace` (default parallelism): **FAIL** (`lld` killed with signal 9 due to parallel link memory pressure)
- `CARGO_BUILD_JOBS=2 cargo test --workspace`: **PASS** (all workspace tests pass)
- `CARGO_BUILD_JOBS=2 cargo xtask ci`: **PASS** (`check-deps: boundary edges valid`, `check-languages: rust_share=100.0%`, `schemas: verified`, `xtask ci: ALL CHECKS PASSED`)

## Binary Targets (`[[bin]]`)

- `crates/fam-cli/Cargo.toml`: `fam`
- `crates/fam-admin/Cargo.toml`: `fam-admin` (check `Cargo.toml` / `src/main.rs`)
- `servers/fs/Cargo.toml`: `fam-fs` (check `Cargo.toml` / `src/main.rs`)
- `servers/sandbox/Cargo.toml`: `fam-sandbox`
- `servers/desktop/Cargo.toml`: `fam-desktop`
- `xtask/Cargo.toml`: `xtask`

## Native `Tool` Implementations (`crates/`)

- `fam-tools-fs`: `ReadFileTool`, `WriteFileTool`, `EditFileTool`, `GlobTool`
- `fam-tools-search`: `GrepTool`
- `fam-tools-shell`: `RunCommandTool`
- `fam-tools-git`: `GitTool`
- `fam-tools-code`: `TestRunTool`
- `fam-tools-web`: `HttpRequestTool`
- `fam-tools-db`: `SqlQueryTool`
- `fam-tools-office`: `DocxReadTool`
- `fam-desktop-core`: `WindowsListTool`

## Critical Wiring Gaps Found

1. `crates/fam-cli/src/main.rs:221` passes `Arc::new(ToolRegistry::new())` (empty!) to `Session::spawn`. None of the native `fam-tools-*` crates are even listed in `crates/fam-cli/Cargo.toml`.
2. `crates/fam-cli/src/main.rs:202` (`run_headless`) does not load `config/` via `fam_config::load_config`.
3. `crates/fam-cli/src/main.rs:284` hardcodes `PathBuf::from("config")` which fails when `fam` is run outside the repo root.
4. `crates/fam-cli/src/main.rs:334` prints a placeholder message instead of launching `fam-tui`.
5. `config/servers.toml` still configures `office`, `web`, `code`, `git` with `command = "node"` pointing to `servers/*/dist/index.js`.
