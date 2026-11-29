# Runtime Entrypoints

| Entrypoint | Target | Status | Notes |
|---|---|---|---|
| `/home/krishna/.local/bin/fam` | Symlink -> `scripts/fam.sh` | **BROKEN** | Runs `node packages/cli/dist/bin/fam.js` -> `ERR_MODULE_NOT_FOUND` for `@fam/shared` |
| `scripts/fam.sh` | Untracked shell script | **BROKEN** | Legacy Node.js launcher; falls back to `pnpm build` which has no `package.json` |
| `scripts/harness.sh` | Untracked shell script | **BROKEN** | Wraps `scripts/fam.sh` and `pnpm ci` |
| `target/release/fam` | Rust binary (`fam-cli`, 9.2 MB) | **RUNS, INCOMPLETE WIRING** | `--help`, `doctor`, `config`, `trace`, `migrate`, `panic`, `memory` work; `-p` uses empty `ToolRegistry::new()`; no-arg prints TUI placeholder |
| `target/debug/fam` | Rust binary (`fam-cli`, 149 MB) | **RUNS, INCOMPLETE WIRING** | Same as release |
| `/home/krishna/anarc/target/release/anarc-ctl` | External Rust binary (5.0 MB) | **EXISTS** | Configured in `config/servers.toml` (`args = ["mcp"]`) |
