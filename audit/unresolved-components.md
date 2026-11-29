# Unresolved Components & Gaps (Phase 0 Baseline)

1. **Broken system launcher (`/home/krishna/.local/bin/fam`):** Symlinks to `scripts/fam.sh` -> Node.js -> `ERR_MODULE_NOT_FOUND`.
2. **Empty `ToolRegistry` in `fam-cli`:** `fam -p` cannot execute any filesystem, shell, git, search, web, db, office, desktop, or browser tools.
3. **Config loading in `fam-cli`:** `run_headless` bypasses `fam_config::load_config`; `config show` fails outside repo root (`"config"` relative path).
4. **Interactive TUI (`fam-tui`) not launched by `fam-cli`:** Running `fam` without `-p` prints a stub message.
5. **Stale `config/servers.toml`:** References `node servers/{office,web,code,git}/dist/index.js` and `target/debug/fam-{fs,sandbox,desktop}`.
6. **ANARC / `fam-browser` integration:** `fam-browser` and `fam-mcp` are not wired into `fam-cli` or tested end-to-end against `/home/krishna/anarc/target/release/anarc-ctl`.
7. **Admin execution (`fam-admin`):** Not yet wired into `fam-cli` or tested end-to-end.
8. **Linker OOM on parallel `cargo test --workspace`:** Unbounded `cargo test` triggers `ld` signal 9; `CARGO_BUILD_JOBS=2` (or `.cargo/config.toml` setting) avoids this.
