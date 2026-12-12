# Migration Status

- **Code Migration (R-P0..R-P10):** All 34 Rust crates compile and pass `CARGO_BUILD_JOBS=2 cargo xtask ci` (96+ tests across workspace). Tracked TS/JS/Python product code is 0 files.
- **Runtime Cutover Status:** **Incomplete at the entrypoint and wiring layers.**
  - System `fam` command still points to legacy `scripts/fam.sh` (Node.js).
  - `fam-cli` binary is not wired to native tools (`ToolRegistry::new()` is empty).
  - `fam-cli` does not launch `fam-tui` when invoked interactively.
  - `config/servers.toml` still points `office`, `web`, `code`, `git` to `node servers/*/dist/index.js`.
  - Untracked `packages/*/dist`, `servers/*/dist`, `node_modules/` remain on disk.
