# Repository Inventory

- **Branch:** `feat/fam-rust-runtime-integrity` (branched from `rust/P10-cutover` @ `081411c`)
- **Workspace crates:** 34 (`crates/*` = 30, `servers/*` = 3, `xtask` = 1)
- **Tracked files:** 529
- **Rust source files (`crates/`, `servers/`, `xtask/`):** 92 files, 17,445 LOC

## Top-Level Directory Layout

| Path | Tracked? | Purpose |
|---|---|---|
| `Cargo.toml`, `Cargo.lock` | Yes | Rust workspace manifest (34 members, edition 2024) |
| `crates/` | Yes | 30 Rust library & CLI crates (`fam-types` .. `fam-cli`, `fam-eval`, `fam-improve`, `fam-tui`, `fam-platform`) |
| `servers/{fs,sandbox,desktop}` | Yes | 3 Rust MCP stdio server crates (`fam-fs`, `fam-sandbox`, `fam-desktop`) |
| `xtask/` | Yes | Rust CI/build/audit task runner (`cargo xtask ci`, `check-languages`, `check-deps`, `gen-schemas`) |
| `config/` | Yes | TOML defaults (`default.toml`, `models.toml`, `policy.toml`, `privacy.toml`, `providers.toml`, `routing.toml`, `servers.toml`) |
| `prompts/` | Yes | Role & model-profile Markdown prompts |
| `schemas/` | Yes | Generated JSON schemas |
| `evals/` | Yes | 72-task offline eval suite + exempt fixtures (`evals/fixtures/apps/fx_app.py`, `evals/fixtures/web/server.*`) |
| `test-projects/` | Yes | Exempt Python test fixture projects (`long-task`, `multi-file-proj`, `task-manager`) |
| `tests/oracle/` | Yes | Migration oracle fixture (`memory.sqlite`) |
| `packages/` | **No (untracked/ignored)** | Leftover `dist/` and `node_modules/` from pre-cutover TS packages (`browser`, `cli`, `core`, `evals`, `improve`, `mcp-host`, `shared`) |
| `servers/{code,git,office,web}` | **No (untracked/ignored)** | Leftover `dist/` and `node_modules/` from pre-cutover TS MCP servers |
| `scripts/` | **No (untracked)** | Leftover `fam.sh` and `harness.sh` invoking `node packages/cli/dist/bin/fam.js` |
| `node_modules/` | **No (gitignored)** | Leftover root pnpm `node_modules/` |
| `fam-evaluation/` | **No (untracked)** | Local evaluation workspace fixtures |
