# Language & Migration Classification Inventory

## Tracked Non-Rust Code

All tracked TypeScript/JS/Python product code was removed in `R-P10-01` (`081411c`). `cargo xtask check-languages --strict` reports:
`rust_files=92, legacy_ts_py_files=0, rust_share=100.0%`

Remaining tracked non-Rust files are:

| Path | Language | Classification | Action |
|---|---|---|---|
| `evals/fixtures/apps/fx_app.py` | Python | Test fixture | Retain (exempt) |
| `evals/fixtures/web/server.ts`, `server.js`, `server.d.ts` | TS / JS | Test fixture | Retain (exempt) |
| `test-projects/long-task/*.py` | Python | Test fixture | Retain (exempt) |
| `test-projects/multi-file-proj/**/*.py`, `requirements.txt` | Python | Test fixture | Retain (exempt) |
| `test-projects/task-manager/**/*.py` | Python | Test fixture | Retain (exempt) |

## Untracked / Leftover Non-Rust Artifacts on Disk

| Path | Language / Type | Classification | Action |
|---|---|---|---|
| `scripts/fam.sh` | Shell | **Dead/broken legacy launcher** | Replace `/home/krishna/.local/bin/fam` with Rust `fam` binary; remove or update `scripts/fam.sh` |
| `scripts/harness.sh` | Shell | **Legacy wrapper** | Remove or update to invoke `cargo` / Rust `fam` |
| `packages/{browser,cli,core,evals,improve,mcp-host,shared}/{dist,node_modules}` | JS / `.d.ts` | **Dead code (leftover build artifacts)** | Clean up after verifying Rust runtime |
| `servers/{code,git,office,web}/{dist,node_modules}` | JS / `.d.ts` | **Dead code (leftover build artifacts)** | Remove from `config/servers.toml` and clean up |
| `node_modules/` | Node deps | **Dead code** | Clean up after verifying no runtime dependency |
| `coverage/*.js` | JS | **Dead code (vitest coverage report)** | Clean up |
