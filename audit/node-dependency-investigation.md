# Node.js Dependency Investigation

## Root Cause of `ERR_MODULE_NOT_FOUND`

When invoking `fam` from the shell, `PATH` resolves to `/home/krishna/.local/bin/fam`, which is a symbolic link to `/home/krishna/Projects/harness/scripts/fam.sh`.
`scripts/fam.sh` executes:
```bash
exec node "$HARNESS_ROOT/packages/cli/dist/bin/fam.js" "$@"
```
Because `R-P10-01` removed the TypeScript source (`packages/shared/`, `packages/cli/src/`, `package.json`, `pnpm-lock.yaml`) while leaving untracked `packages/*/dist/` and broken `node_modules/` symlinks on disk, running `fam` fails immediately with:
```
Error: Cannot find package '/home/krishna/Projects/harness/packages/cli/node_modules/@fam/shared/index.js' imported from /home/krishna/Projects/harness/packages/cli/dist/bin/fam.js
  code: 'ERR_MODULE_NOT_FOUND'
```

## Complete Node Invocation Table

| Location | Node invocation | Purpose | Required? | Classification | Resolution |
|---|---|---|---|---|---|
| `/home/krishna/.local/bin/fam` -> `scripts/fam.sh` | `node packages/cli/dist/bin/fam.js` | Legacy CLI launcher | No | Legacy product code | Replace `/home/krishna/.local/bin/fam` symlink with `target/release/fam` (or `cargo install --path crates/fam-cli`); remove `scripts/fam.sh` |
| `scripts/harness.sh` | Calls `scripts/fam.sh` and `pnpm ci` / `pnpm build` | Legacy dev wrapper | No | Legacy product code | Remove or replace with `cargo xtask` |
| `config/servers.toml` (`[servers.office]`) | `command = "node"`, `args = ["servers/office/dist/index.js"]` | Legacy TS office MCP server | No | Legacy product code | Superseded by native `fam-tools-office` (`DocxReadTool`); remove stale `node` entry |
| `config/servers.toml` (`[servers.web]`) | `command = "node"`, `args = ["servers/web/dist/index.js"]` | Legacy TS web MCP server | No | Legacy product code | Superseded by native `fam-tools-web` (`HttpRequestTool`); remove stale `node` entry |
| `config/servers.toml` (`[servers.code]`) | `command = "node"`, `args = ["servers/code/dist/index.js"]` | Legacy TS code MCP server | No | Legacy product code | Superseded by native `fam-tools-code` (`TestRunTool`); remove stale `node` entry |
| `config/servers.toml` (`[servers.git]`) | `command = "node"`, `args = ["servers/git/dist/index.js"]` | Legacy TS git MCP server | No | Legacy product code | Superseded by native `fam-tools-git` (`GitTool`); remove stale `node` entry |
| `crates/fam-tools-code/src/lib.rs` | `"runner": {"enum": ["cargo", "pnpm", "pytest", "go"]}` | Optional test runner for user projects | Only when testing JS/TS user repos | External integration | Retain (`pnpm` is a supported target-project test runner, not a FAM runtime dependency) |
| `config/policy.toml` / `crates/fam-config/src/lib.rs` | `"pnpm test"`, `"npm test"`, `"pnpm lint"` | Default command prefix allowlist | No | Policy configuration | Retain (harmless allowlist entries for user projects) |

## Controlled Environment Test Results

- **Environment A (Node.js + `node_modules` present):**
  - `/home/krishna/.local/bin/fam --help` -> **FAIL** (`ERR_MODULE_NOT_FOUND` for `@fam/shared/index.js`).
  - `./target/release/fam --help` -> **PASS**.
- **Environment B (Node.js present, `node_modules` absent):**
  - `/home/krishna/.local/bin/fam --help` -> **FAIL** (`ERR_MODULE_NOT_FOUND`).
  - `./target/release/fam --help` -> **PASS**.
- **Environment C (Node.js unavailable, `PATH=/usr/bin:/bin`):**
  - `./target/release/fam --help` -> **PASS** (zero Node.js dependency).
  - `./target/release/fam doctor` -> **PASS**.
