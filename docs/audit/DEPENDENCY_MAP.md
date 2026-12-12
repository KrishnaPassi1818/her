# Workspace Dependency Map (P0)

**Date:** 2026-12-12  
**Source:** `cargo metadata --no-deps --format-version 1` (`34` workspace members)

## 1. Crate Inventory & Internal Dependency Edges

| Crate | Edition | Bins | Internal Workspace Dependencies |
|---|---|---|---|
| `fam-types` | 2024 | — | `[]` |
| `fam-sys` | 2024 | — | `[]` |
| `fam-platform` | 2021 | — | `[]` |
| `fam-config` | 2024 | — | `fam-types` |
| `fam-context` | 2024 | — | `fam-types` |
| `fam-eval` | 2024 | — | `fam-types` *(unused warning)* |
| `fam-improve` | 2024 | — | `fam-types` *(unused warning)* |
| `fam-memory` | 2024 | — | `fam-types` *(unused warning)* |
| `fam-policy` | 2024 | — | `fam-types` |
| `fam-sandbox-core` (`crates/fam-sandbox`) | 2024 | — | `fam-types` *(unused warning)* |
| `fam-session` | 2024 | — | `fam-types` |
| `fam-testkit` | 2024 | — | `fam-types` |
| `fam-trace` | 2024 | — | `fam-types` |
| `fam-tui` | 2021 | `fam-tui` | `[]` |
| `xtask` | 2024 | `xtask` | `fam-types` |
| `fam-provider` | 2024 | — | `fam-types`, `fam-testkit` |
| `fam-tools` | 2024 | — | `fam-context`, `fam-policy`, `fam-provider`, `fam-trace` *(unused)*, `fam-types` |
| `fam-admin` | 2024 | `fam-admin` | `fam-tools` *(unused)*, `fam-types` |
| `fam-browser` | 2024 | — | `fam-tools` *(unused)*, `fam-types` |
| `fam-mcp` | 2024 | — | `fam-tools` *(unused)*, `fam-types` |
| `fam-tools-code` | 2024 | — | `fam-sandbox-core`, `fam-tools`, `fam-types` |
| `fam-tools-db` | 2024 | — | `fam-sandbox-core`, `fam-tools`, `fam-types` |
| `fam-tools-fs` | 2024 | — | `fam-sandbox-core`, `fam-tools`, `fam-types`, `fam-policy` |
| `fam-tools-git` | 2024 | — | `fam-sandbox-core`, `fam-tools`, `fam-types` |
| `fam-tools-office` | 2024 | — | `fam-sandbox-core`, `fam-tools`, `fam-types` |
| `fam-tools-search` | 2024 | — | `fam-sandbox-core`, `fam-tools`, `fam-types` |
| `fam-tools-shell` | 2024 | — | `fam-sandbox-core`, `fam-tools`, `fam-types` |
| `fam-tools-web` | 2024 | — | `fam-tools`, `fam-types` |
| `fam-desktop` (`servers/desktop`) | 2021 | `fam-desktop` | `fam-platform` |
| `fam-desktop-core` (`crates/fam-desktop`) | 2024 | — | `fam-desktop`, `fam-platform`, `fam-tools`, `fam-types` |
| `fam-fs` (`servers/fs`) | 2021 | `fam-fs` | `fam-testkit` |
| `fam-sandbox` (`servers/sandbox`) | 2021 | `fam-sandbox` | `fam-sandbox-core` |
| `fam-agent` | 2024 | — | `fam-config` *(unused)*, `fam-context`, `fam-memory` *(unused)*, `fam-policy`, `fam-provider`, `fam-session`, `fam-tools`, `fam-trace`, `fam-types`, `fam-sandbox-core`, `fam-testkit` |
| `fam-cli` | 2024 | `fam` | All `fam-*` libraries except `fam-admin`, `fam-improve`, `fam-sys`, `fam-tui` |

## 2. Manifest & Boundary Findings

- **Boundary cleanliness:** `fam-types` has zero internal dependencies (`cargo xtask check-deps` passes). No circular crate dependencies exist.
- **Edition & lint inheritance split:** 5 crates (`fam-desktop`, `fam-fs`, `fam-platform`, `fam-sandbox`, `fam-tui`) remain on `edition = "2021"` and omit `[lints] workspace = true`.
- **Unused workspace dependencies (`Cargo.toml`):** `fam-admin`, `fam-improve`, `fam-sys` are declared in `[workspace.dependencies]` but not referenced by any member crate.
- **Unused crate dependencies (Cargo warnings):** `fam-admin -> fam-tools`, `fam-agent -> fam-config, fam-memory`, `fam-browser -> fam-tools`, `fam-eval -> fam-types`, `fam-fs -> thiserror`, `fam-improve -> fam-types`, `fam-mcp -> fam-tools`, `fam-memory -> fam-types`, `fam-sandbox-core -> fam-types`, `fam-sys -> thiserror`, `fam-testkit -> futures`, `fam-tools -> fam-trace`, `fam-tui -> tokio`.
- **Unwired crates:** `fam-tui`, `fam-admin`, and `fam-improve` are not yet wired into `fam-cli`.
