# HER Project Rename & Publication Report

## 1. Old and New Project Identity

| Attribute | Previous (`Aanya`) | Canonical (`HER`) |
|---|---|---|
| Project Name | `Aanya` | `HER` |
| CLI Command | `aanya` (with `fam` shim) | `her` (with optional `aanya` forwarding shim) |
| TUI Binary | `aanya-tui` | `her-tui` |
| Rust Crate Prefix | `aanya-*` | `her-*` |
| Config / Data Dir | `~/.aanya` (and XDG `aanya`) | `~/.her`, `~/.config/her`, `~/.local/share/her`, `~/.cache/her` |
| Project Local Dir | `.aanya` | `.her` |
| Env Prefix | `AANYA_*` (fallback `FAM_*`) | `HER_*` (fallback `AANYA_*`, `FAM_*`) |
| GitHub Repository | `https://github.com/KrishnaPassi1818/aanya` | `https://github.com/KrishnaPassi1818/her` |

## 2. Files and Directories Renamed

- **Workspace crate directories (`31` crates):** `crates/aanya-*` → `crates/her-*` (`her-admin`, `her-agent`, `her-browser`, `her-cli`, `her-config`, `her-context`, `her-desktop`, `her-eval`, `her-improve`, `her-mcp`, `her-memory`, `her-platform`, `her-policy`, `her-provider`, `her-sandbox`, `her-session`, `her-sys`, `her-testkit`, `her-tools`, `her-tools-code`, `her-tools-db`, `her-tools-email`, `her-tools-fs`, `her-tools-git`, `her-tools-office`, `her-tools-search`, `her-tools-shell`, `her-tools-web`, `her-trace`, `her-tui`, `her-types`).
- **Module & source renames:**
  - `crates/her-cli/src/fam_shim.rs` → `crates/her-cli/src/aanya_shim.rs`
  - `crates/her-cli/src/bench_aanya.rs` → `crates/her-cli/src/bench_her.rs`
  - `crates/her-eval/src/aanya_bench.rs` → `crates/her-eval/src/her_bench.rs`
- **Config, schema, and benchmark directories/files:**
  - `.aanya/` → `.her/` (`.her/immutable.txt`)
  - `schemas/aanya-error.schema.json` → `schemas/her-error.schema.json`
  - `benchmarks/aanya/` → `benchmarks/her/` (`tasks/{easy,medium,hard,holdout}.json`)

## 3. Rust Crates and Binaries Updated

- **Cargo workspace & manifests (`35` workspace members):**
  - Updated `Cargo.toml`, `xtask/Cargo.toml`, `crates/*/Cargo.toml`, and `servers/{desktop,fs,sandbox}/Cargo.toml` to `her-*` names and `repository = "https://github.com/KrishnaPassi1818/her"`.
  - Updated MCP server package and `serverInfo` identities: `her-fs`, `her-sandbox`, `her-desktop`, plus `her-mcp` `clientInfo` and `her-admin`.
  - Updated core Rust types and benchmark types: `HerError`, `HerConfig`, `HerDifficulty`, `HerSplit`, `HerVerifier`, `HerTaskSpec`, `HerTaskResult`, `HerSuiteReport`, `HerDesktopBackend`.
- **Binaries built and installed (`./scripts/install.sh`):**
  - Canonical CLI: `/home/krishna/.local/bin/her` (`crates/her-cli/src/main.rs`)
  - Ratatui TUI: `/home/krishna/.local/bin/her-tui` (`crates/her-tui/src/main.rs`)
  - Optional compatibility alias: `/home/krishna/.local/bin/aanya` (`crates/her-cli/src/aanya_shim.rs`) forwarding arguments and exit code to `her`.
  - Shell completions installed for Bash, Zsh, and Fish (`her`, `_her`, `her.fish`) under `${XDG_DATA_HOME:-$HOME/.local/share}`.

## 4. CLI Verification Results

Verified in a clean environment (`env -i PATH="$HOME/.local/bin:/usr/bin:/bin" HOME="$TMP_HOME"`, no Node.js or Python required):

- `which her her-tui aanya` → `/home/krishna/.local/bin/her`, `/home/krishna/.local/bin/her-tui`, `/home/krishna/.local/bin/aanya`
- `her --version` → `her 0.1.0`
- `aanya --version` (compat shim) → `her 0.1.0`
- `her-tui --version` → `her-tui 0.1.0`
- `her --help` → displays `her: local-first Rust AI agent harness`, `Usage: her [OPTIONS] [PROMPT] [COMMAND]`
- `her doctor` → `[PASS] OS`, `[PASS] Config`, `[PASS] DataDirs`, `[PASS] Ollama (1 models)`, `[PASS] Git`, `[PASS] LibreOffice`, `[PASS] Bubblewrap (bwrap active)`, `[PASS] WebDriver (chrome, chromium, brave)`, `[PASS] FixtureServer`, `[PASS] TerminalDryCheck`; `[WARN] Desktop` (headless `env -i` lacks `WAYLAND_DISPLAY`/`DISPLAY` and `ydotool`/`xdotool`), `[WARN] ANARC` (`anarc-ctl` optional external binary absent).
- `her tools list` → exited 0.
- `~/.local/bin/her --verbose --no-log "Reply with the single word: READY"` → printed `Goal: Reply with the single word: READY` and `READY` via local Ollama.
- `~/.local/bin/her bench run --suite her --split primary --filter E01 --report-dir "$TMP_REP" --run-id her-smoke` → `[her-bench] => E01 PASS (score 100/100, 3430ms, 2 tool calls)`.

## 5. Configuration & Data Migration Results

- Implemented safe, idempotent, non-destructive migration in `crates/her-memory/src/migrate.rs` and `crates/her-cli/src/main.rs`:
  - Supports `~/.aanya` / `~/.fam` → `~/.her` and XDG directories (`~/.config/aanya` → `~/.config/her`, `~/.local/share/aanya` → `~/.local/share/her`, `~/.cache/aanya` → `~/.cache/her`).
  - Preserves source directories, writes TOML backups to `<src>/backup-pre-her`, skips overwriting existing HER files (recording any conflicts in `manual_review_paths`), validates TOML syntax and effective config loading, and records `.migrated-from-legacy` for idempotence.
- Observed on host: `/home/krishna/.aanya` migrated non-destructively to `/home/krishna/.her` with backup preserved in `/home/krishna/.aanya/backup-pre-her` and marker `/home/krishna/.her/.migrated-from-legacy` (`migrated from /home/krishna/.aanya`).
- `~/.local/bin/her migrate --dry-run` verified `"validated_effective": true`, `validated_configs: 8`, `memory_items_verified: 4`, `skipped_existing_configs: 8`, `copied_configs: 0` (confirming existing `/home/krishna/.her` files are not overwritten).
- Manual action if customizing later: if you edited files in `~/.aanya/*.toml` after migration, merge them manually into `~/.her/*.toml` (listed in `manual_review_paths` by `her migrate --dry-run`).

## 6. Validation Pipeline & Test Outcomes

All commands below ran after code/config edits and exited `0`:

| Check / Command | Scope & Outcome |
|---|---|
| `cargo fmt --all -- --check` | Passed (zero formatting diffs) |
| `CARGO_BUILD_JOBS=2 cargo clippy --workspace --all-targets --all-features -- -D warnings` | Passed (zero warnings across all targets and features) |
| `CARGO_BUILD_JOBS=2 cargo test --workspace --all-features` | Passed (all unit, integration, and doc tests green) |
| `CARGO_BUILD_JOBS=2 cargo build --workspace --release` | Passed (1m 45s) |
| `CARGO_BUILD_JOBS=2 cargo xtask ci` | Passed (`check-deps: boundary edges valid`, `check-languages: rust_files=127, legacy_ts_py_files=0, rust_share=100.0%`, `schemas: verified`) |
| `./scripts/run-all-tests.sh --layer all` | Passed all 14 layers (`L0-fmt`, `L0-clippy`, `L0-langs`, `L0-deps`, `L1-unit`, `L2-contract`, `L2-mcp`, `L3-policy`, `L4-desktop`, `L4-fs`, `L4-browser`, `L4-cross`, `L4-sandbox`, `L6-inject`) |
| `./scripts/install.sh` | Passed (`her: OK`, `aanya: OK`, `her-tui: OK` SHA-256 verified, installed to `~/.local/bin`) |

## 7. Remaining Legacy References and Reasons

Search across active files confirms only intentional compatibility code, migration logic, and historical records retain `aanya`/`fam`:

- **Compatibility alias:** `crates/her-cli/Cargo.toml`, `crates/her-cli/src/aanya_shim.rs`, `scripts/install.sh` (optional `aanya` forwarding shim to `her`), `crates/her-platform/src/linux/mod.rs` (process-kill guard protecting `her`, `aanya`, `fam`), `crates/her-cli/src/bench_her.rs` (`--suite` alias note).
- **Data & config migration:** `crates/her-memory/src/migrate.rs`, `crates/her-memory/src/lib.rs`, `crates/her-cli/src/main.rs`, `crates/her-cli/tests/cli_tests.rs`, `crates/her-agent/src/hooks.rs` (`HER.md`/`AANYA.md`/`FAM.md`/`AGENTS.md` and `.aanya/commands` fallback).
- **Environment variable fallbacks:** `HER_*` is canonical everywhere, with `AANYA_*` / `FAM_*` fallback retained in `her-config`, `her-policy`, `her-browser`, `her-cli`, `servers/fs`, `servers/desktop`, `servers/sandbox`, and `scripts/install.sh`.
- **Historical archives & oracle data (preserved immutable):** `docs/PROGRESS.md` prior entries, `CHANGELOG.md` `[0.1.0-aanya]` entry, `docs/tasks.md` completed phase history, `docs/audit/`, `docs/engineering/`, `docs/integration/`, `docs/benchmarks/{results.json,RESULTS.md,HOLDOUT_RESULTS.md,FAILURE_ANALYSIS.md,TOOL_SELECTION.md,RECOVERY_ANALYSIS.md,runs/}`, `reports/`, `audit/`, `evaluation/`, and `tests/oracle/`.

## 8. Security & Secret Scan Results

- `git ls-files` verified zero `.env`, `*.pem`, `*.key`, `target/`, `node_modules/`, `*.sqlite-shm`, `*.sqlite-wal`, or `.vscode/` files are tracked.
- Regex secret scan across `git log origin/feat/aanya-rust-migration..HEAD -p` (`mstrl_`, `AIza...`, `ghp_...`, `gho_...`, `sk-...`, private key headers) returned zero matches.
- Local `.env` and `.vscode/settings.json` remain untracked and excluded from Git.

## 9. Commit History (`chore/rename-aanya-to-her`)

- `16808f6` — `fix(tui): wire tui-backend NDJSON IPC, per-turn cancellation, and approval aliases`
- `9cf382a` — `refactor(core): update Rust workspace and crate naming to her-*`
- `359210c` — `refactor(cli): rename executable, TUI prompt, and shell completions to her`
- `e87fa23` — `chore(config): migrate configuration, environment variables, and user data paths to HER`
- `07308e3` — `test(rename): update benchmark suites, fixtures, and validation tests for HER`
- `ee8b47e` — `chore(release): update GitHub workflows, install scripts, and CI tooling`
- `1619a54` — `docs(rename): update documentation and repository references`
- `9b6b831` — `fix(tests): fix Option comparison in live desktop and anarc test guards`
- `4560dbe` — `chore(rename): align remaining env fallbacks, crate metadata, and doc examples to HER`
- Final commit — `docs(report): add HER rename report and update progress log`

## 10. GitHub Repository URL & Remote

- **Canonical URL:** `https://github.com/KrishnaPassi1818/her`
- **Legacy Redirect Verified:** `curl -sI https://github.com/KrishnaPassi1818/aanya` → `HTTP/2 301`, `location: https://github.com/KrishnaPassi1818/her`
- **Local Remote:** `origin https://github.com/KrishnaPassi1818/her.git` (`fetch` and `push`)

## 11. Branch & Push Status

- Active branch: `chore/rename-aanya-to-her` (pushed to `origin/chore/rename-aanya-to-her`; existing `main` and `feat/aanya-rust-migration` histories were not rewritten or force-pushed).

## 12. Remaining Optional / Manual Actions

- Review and merge PR / branch `chore/rename-aanya-to-her` into `main` on GitHub once CI checks complete on the remote.
- Remove legacy `~/.aanya` / `~/.fam` directories manually only after confirming all personal customizations in `~/.her` are satisfactory.
