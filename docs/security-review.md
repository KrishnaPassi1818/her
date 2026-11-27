# Security Review (`R-P9-08`, 2026-11-27)

## 1. Memory Safety & `unsafe` Audit
- All new Rust crates (`fam-types`, `fam-config`, `fam-trace`, `fam-testkit`, `fam-provider`, `fam-context`, `fam-memory`, `fam-policy`, `fam-sandbox-core`, `fam-tools`, `fam-session`, `fam-tools-*`, `fam-mcp`, `fam-browser`, `fam-desktop-core`, `fam-admin`, `fam-agent`, `fam-cli`, `fam-eval`, `fam-improve`, `xtask`) enforce `#![forbid(unsafe_code)]` via `[workspace.lints.rust]`.
- `fam-sys` is the sole crate permitted to contain `unsafe` (currently **0 `unsafe` blocks**).
- Panics (`unwrap_used`, `expect_used`, `panic`, `indexing_slicing`) are denied workspace-wide via Clippy.

## 2. Filesystem & Process Isolation
- `WorkspaceRoot` (`fam-sandbox-core`) uses `cap_std::fs::Dir` + `SafePath` newtype, blocking `..` traversal, absolute paths, and symlink escapes at the VFS boundary.
- `run_sandboxed` clears environment (`env_clear()`), sets `kill_on_drop(true)`, enforces timeouts and output caps, and detects `bwrap` availability.

## 3. Policy, Privacy, Secrets & Admin
- `PermissionGate` enforces precedence (`pause_all` > `deny` > `plan` > `admin`/Tier 4 never auto-approved > `allow` > `command_prefix_allowlist` > session grants > tier default).
- `PrivacyGate` flags `local_only` paths and scans for secrets; `SecretValue` uses `secrecy::SecretString` (`zeroize`) with `[REDACTED]` `Debug`/`Display`.
- `JsonlTracer` redacts secrets before writing to disk.
- `fam-admin` rejects raw shells (`sh`, `bash`, `zsh`, `dash`) and shell metacharacters, and records every action in a SHA-256 hash-chained audit log (`verify_audit_chain`).
- `cloud-providers` Cargo feature is **off by default** and never enabled in CI/eval builds (M3).
