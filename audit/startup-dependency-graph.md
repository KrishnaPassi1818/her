# Startup Dependency Graph

## Intended Startup Dependencies (`fam`)

1. **OS / Kernel:** Linux x86_64 (`fam-sys`, `fam-platform`).
2. **Filesystem Config:** `~/.fam/*.toml` merged over bundled/repo `config/*.toml` defaults.
3. **Ollama Service (for `-p` / TUI agent turns):** `http://127.0.0.1:11434` (optional for `doctor`, `config`, `trace`, `migrate`, `panic`, `memory`).
4. **Optional External Binaries:**
   - `git` (for `fam-tools-git`)
   - `soffice` / LibreOffice (for `fam-tools-office` PDF/conversion if used)
   - `bwrap` / Bubblewrap (optional sandbox isolation in `fam-sandbox-core`)
   - `/home/krishna/anarc/target/release/anarc-ctl` (optional ANARC browser MCP)
5. **Node.js:** **NOT required** for core `fam` startup or native tools. Only needed if an explicit third-party Node MCP server is configured.
