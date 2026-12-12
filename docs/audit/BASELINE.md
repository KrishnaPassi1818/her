# Baseline Report (P0)

**Date:** 2026-12-12  
**Branch:** `feat/fam-rust-runtime-integrity`  
**HEAD:** `86d8a1f` (`feat(cli,docs): complete AX-8 doctor checks, fam test, scripts/run-all-tests.sh and final report`)  
**Remote:** `origin` -> `https://github.com/KrishnaPassi1818/fam.git`  
**Audit Plan Reference:** `/home/krishna/Downloads/fam_audit.md` (Section 1.2)

> Note: Earlier baseline artifacts in `audit/` reflect the pre-AX Nov 29 cutover state; this directory (`docs/audit/`) records the verified post-AX-8 baseline prior to the Aanya transformation.

## 1. Git & Working Tree State

- `git status --short`:
  - `M Cargo.lock` (1 hunk in `fam-eval` dependencies: `globset` -> `regex`)
  - `?? .vscode/` (`settings.json`)
- Recent commits (`git log -10 --oneline`):
  - `86d8a1f` `feat(cli,docs): complete AX-8 doctor checks, fam test, scripts/run-all-tests.sh and final report`
  - `6488220` `docs(eval): record AX-7 dev, val and one-shot holdout reports with gap analysis`
  - `14d20e1` `fix(prompts): clarify multi-file glob+edit and exact output quoting for qwen35 (fixes AX-7 class:model_reasoning)`
  - `7c4ba79` `fix(desktop,browser): route pid=1 to permission gate and handle browser submit variants (fixes AX-7 class:arg_schema)`
  - `aea2c96` `fix(agent,browser): wire system prompt, lower temp, and add browser schemas (fixes AX-7 class:tool_selection)`
  - `cc65e1f` `feat(eval): complete AX-6 verifiers, 64-task catalog and live dev baseline`
  - `70f11e7` `feat(e2e): complete AX-5 cross-server E2E, chaos, concurrency and 20x determinism gate`
  - `8b74fc4` `feat(browser): complete AX-4 fixture site, portable ANARC resolution, resilience and injection tests`
  - `e6605d6` `feat(fs): complete AX-3 filesystem hardening, confinement fuzz, persistent undo and E2E suite`
  - `7a2e3dc` `docs(progress): record AX-2 desktop automation completion`

## 2. Host & Environment Snapshot

Observed via `nvidia-smi`, `ollama list`, `which`, and `./target/debug/fam doctor`:

| Component | Status | Observed Value |
|---|---|---|
| OS / Arch | PASS | `linux (x86_64)` (Omarchy) |
| Desktop | PASS | `session=wayland`, `compositor=Hyprland` (missing optional `ydotool`, `xdotool`) |
| GPU | PASS | `NVIDIA GeForce RTX 4050 Laptop GPU, 6141 MiB, 5250 MiB` free |
| Ollama | PASS | Connected at `http://127.0.0.1:11434` (`qwen3.5:4b`, `3.3 GB`) |
| Git | PASS | `git version 2.56.1` |
| LibreOffice | PASS | `LibreOffice 26.8.3.1 680(Build:1)` |
| Bubblewrap | PASS | Available (`sandbox_mode=bwrap active`) |
| Browsers / WebDriver | PARTIAL | `/usr/bin/chromium`, `/usr/bin/brave`, `/usr/bin/chromedriver` present; `google-chrome` and `anarc-ctl` absent |
| FixtureServer | PASS | Smoke OK (`http://127.0.0.1:33881/`) |
| TerminalDryCheck | PASS | `xterm`, `foot`, `alacritty` |
| Installed binary | LEGACY NAME | `/home/krishna/.local/bin/fam -> /home/krishna/Projects/harness/target/release/fam`; `aanya` not present |

## 3. Build, Lint, and Test Baseline

| Command | Result | Details |
|---|---|---|
| `cargo fmt --all -- --check` | PASS | Exit 0, zero formatting diffs |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | PASS | Exit 0 (Cargo emits manifest warnings for unused deps and 5 crates missing `[lints] workspace = true`) |
| `cargo test --workspace --all-features` | PASS | Exit 0 (`92` test runners, `149` passed, `0` failed, `0` ignored) |
| `cargo xtask ci` | PASS | Exit 0 (`124` runners incl. doctests, `149` passed, `0` failed; `check-deps: boundary edges valid`; `check-languages: rust_files=119, legacy_ts_py_files=0, rust_share=100.0%`; `schemas: verified`) |
| `CARGO_BUILD_JOBS=2 cargo build --workspace --release` | PASS | Exit 0 in `1m 57s` |

## 4. Secrets & Tracked Artifacts Audit

- `git ls-files | grep -iE '\.env|secret|\.pyc|node_modules|dist/|target/|cookies|sqlite|\.db$'` matched only:
  - `crates/fam-policy/src/secrets.rs` (implementation source)
  - `tests/oracle/data/memory.sqlite` (migration oracle fixture)
  - `tests/oracle/golden/24-privacy-gate-secret-redaction.jsonl` (golden test fixture)
- Uncommitted `.env` exists locally (gitignored, not tracked).
- Legacy pre-Rust fixture artifacts exist inside `evals/fixtures/web/` (`server.js`, `server.d.ts`, maps) and `test-projects/*/__pycache__/` as untracked/ignored files on disk.
