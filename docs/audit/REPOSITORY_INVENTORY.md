# Repository Inventory (P0)

**Date:** 2026-12-12  
**Tracked Files (`git ls-files`):** `585`  
**Workspace Members (`cargo metadata --no-deps`):** `34`

## 1. Tracked Files by Top-Level Path

| Top-level path | Count | Purpose |
|---|---:|---|
| `crates/` | 125 | 30 Rust core/tool/provider/CLI/TUI/eval crates (`fam-*`) |
| `evaluation/` | 120 | Historical benchmark data (`baseline-ts`, reports) |
| `evals/` | 75 | 72-task eval suite + fixtures (`evals/fixtures/apps/fx_app.py`, `evals/fixtures/web/server.ts`) |
| `docs/` | 68 | Architecture, contracts, decisions, engineering/AX reports, progress |
| `tests/` | 61 | Golden parity oracles (`tests/oracle/golden/*.jsonl`, `data/`, `fixtures/`) |
| `servers/` | 28 | 3 Rust MCP server crates (`fs`, `sandbox`, `desktop`) |
| `reports/` | 20 | Historical V3 evaluation reports |
| `benchmarks/` | 19 | V3 + AX benchmark JSON task catalogs (`378` tasks incl. `64` AX tasks) |
| `test-projects/` | 16 | Python & office sample fixture projects (`long-task`, `multi-file-proj`, `task-manager`, `schedule.*`) |
| `audit/` | 10 | Pre-AX Nov 29 cutover audit snapshot |
| `prompts/` | 10 | Role (`assistant`, `coder`, `router`) and model-profile (`qwen35`, etc.) markdown prompts |
| `config/` | 8 | Default TOML config (`default.toml`, `models.toml`, `policy.toml`, `privacy.toml`, `providers.toml`, `routing.toml`, `servers.toml`, `servers.local.toml.example`) |
| `schemas/` | 8 | Generated `schemars` JSON schemas for `fam-types` |
| `.github/` | 2 | CI workflows (`ci.yml`, `rust-ci.yml`) |
| `scripts/` | 2 | `ci-desktop.sh`, `run-all-tests.sh` |
| `xtask/` | 2 | Workspace build/lint/schema/language gate runner |
| Root config/docs | 11 | `Cargo.toml`, `Cargo.lock`, `AGENTS.md`, `README.md`, `clippy.toml`, `deny.toml`, `rust-toolchain.toml`, `rustfmt.toml`, `.gitignore`, `.cargo/config.toml`, `.fam/immutable.txt` |

## 2. Tracked Files by Extension

`md`: 186, `rs`: 119, `json`: 118, `jsonl`: 79, `toml`: 54, `py`: 12 (fixtures/test-projects only), `txt`: 4, `yml`: 2, `sh`: 2, `ts`: 1 (`evals/fixtures/web/server.ts`), `sqlite`: 1, `docx`: 1, `pdf`: 1, `xlsx`: 1, `csv`: 1, other/root files: 5.

## 3. Binary Targets

| Binary | Crate | Status |
|---|---|---|
| `fam` | `crates/fam-cli` | Primary CLI + headless/eval runner (needs rename to `aanya` + optional `fam` shim) |
| `fam-tui` | `crates/fam-tui` | Standalone Ratatui TUI binary (not yet launched directly by `fam-cli`) |
| `fam-admin` | `crates/fam-admin` | Privileged command broker with hash-chained audit log (not yet wired into `fam-cli`) |
| `fam-fs` | `servers/fs` | Rust MCP stdio filesystem server (30 tools) |
| `fam-sandbox` | `servers/sandbox` | Rust MCP stdio process/code sandbox server (10 tools) |
| `fam-desktop` | `servers/desktop` | Rust MCP stdio desktop/system server (19 tools) |
| `xtask` | `xtask` | Local CI / schema / dependency / language gate runner |

## 4. `fam` Identity Footprint Requiring Migration to `aanya`

- Cargo workspace & crates: all 33 `fam-*` crates and binaries under `crates/` and `servers/`.
- Config & data directories: `~/.fam`, `./.fam`, `config/default.toml` (`dataDir = "~/.fam"`), `crates/fam-config`, `crates/fam-cli`, `crates/fam-memory` (`migrate_fam_home`), `.fam/immutable.txt`.
- Environment variables: `FAM_WRITE_ROOTS`, `FAM_AUTHORIZED_ROOTS`, `FAM_ANARC_CTL`, `FAM_LOG_LEVEL`, `FAM_LIVE`, `FAM_LIVE_DESKTOP`, `FAM_LIVE_ANARC`, `FAM_*` config overrides.
- Repository & documentation: `origin` remote (`KrishnaPassi1818/fam`), `README.md`, `docs/*`, `scripts/*`, `.github/workflows/*`, `xtask/src/main.rs`.
