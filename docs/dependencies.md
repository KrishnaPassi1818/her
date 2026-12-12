# Approved Rust Dependencies (`R-P1-08`)

Every dependency added to `[workspace.dependencies]` or any `crates/*/Cargo.toml` must be vetted and recorded here before merging.

## Vetting Checklist
1. Active maintenance (recent releases, responsive maintainers, no `RUSTSEC` advisories in `cargo audit`).
2. Permissive license allowed by `deny.toml` (`MIT`, `Apache-2.0`, `BSD-*`, `ISC`, `MPL-2.0`, `Zlib`).
3. Minimal `unsafe` surface (audited via `cargo geiger` / `docs/unsafe-audit.md`).
4. `default-features = false` preferred where practical to control compile time and binary size.

## Phase 1 Approved Set

| Crate | Purpose | Alternatives Considered | License | Notes |
|---|---|---|---|---|
| `serde` (`derive`) | Serialization/deserialization | `miniserde`, `nanoserde` | MIT OR Apache-2.0 | Industry standard; zero-copy `Cow` support |
| `serde_json` | JSON parsing & emission | `simd-json` | MIT OR Apache-2.0 | Standard; `simd-json` requires unsafe |
| `schemars` (`0.8`) | JSON Schema generation from Rust types | hand-written schemas | MIT | Ensures 1:1 schema parity with `CONTRACTS.md` |
| `toml` (`0.8`) | TOML config parsing with span/line errors | `toml_edit` | MIT OR Apache-2.0 | `toml_edit` planned if format-preserving writes needed |
| `thiserror` (`2.0`) | Typed crate-level errors | `snafu`, manual `impl Error` | MIT OR Apache-2.0 | Zero-cost derive |
| `anyhow` (`1.0`) | Binary-edge error context (`xtask`, CLI) | `eyre`, `miette` | MIT OR Apache-2.0 | Restricted to binary edges only |
| `clap` (`4.5`, `derive`) | CLI parsing (`xtask`, `fam-cli`) | `argh`, `bpaf` | MIT OR Apache-2.0 | Supports completions & man pages |
| `tokio` (`1.40`, `full`) | Async runtime, channels, process/net I/O | `smol`, `async-std` | MIT | Standard ecosystem runtime |
| `futures` (`0.3`) | Stream traits & combinators | `futures-lite` | MIT OR Apache-2.0 | Used by `Provider` & `Session` streams |
| `tracing` (`0.1`) | Structured diagnostics & spans | `log` | MIT | Zero-overhead when disabled |
| `tracing-subscriber` (`0.3`) | `EnvFilter`, fmt & JSON layers | custom subscriber | MIT | Filtered via `FAM_LOG_LEVEL` / `RUST_LOG` |
| `regex` (`1.10`) | Secret redaction & pattern matching | `aho-corasick` | MIT OR Apache-2.0 | Linear-time guarantees (no ReDoS) |
| `tempfile` (`3.10`) | Ephemeral test workspaces & atomic writes | manual `std::env::temp_dir` | MIT OR Apache-2.0 | Safe RAII cleanup |

## Phase 2 Approved Set

| Crate | Purpose | Alternatives Considered | License | Notes |
|---|---|---|---|---|
| `bytes` (`1.7`) | Zero-copy byte buffers for streaming NDJSON | `Vec<u8>` | MIT | Used in `fam-provider` |
| `reqwest` (`0.12`, `rustls-tls`, `stream`, `json`, no default features) | Async HTTP client for Ollama | `hyper`, `ureq` | MIT OR Apache-2.0 | Pure-Rust TLS (`rustls`) |
| `tokio-util` (`0.7`) | `CancellationToken` for cooperative stream/tool cancel | raw `watch`/`oneshot` | MIT | Structured concurrency |
| `rusqlite` (`0.32`, `bundled`) | Embedded SQLite WAL memory store | `sqlx` | MIT | Bundles SQLite C lib for reproducible builds |
| `sha2` (`0.10`) | Deterministic content-addressed blob handles | `blake3` | MIT OR Apache-2.0 | Matches TS `BlobStore` |

## Phase 3 Approved Set

| Crate | Purpose | Alternatives Considered | License | Notes |
|---|---|---|---|---|
| `cap-std` (`3.4`) | Capability-based FS access preventing symlink escapes | raw `std::fs` + `canonicalize` | Apache-2.0 WITH LLVM-exception OR MIT | Enforces root confinement at VFS level |
| `globset` (`0.4`) | Compiled allow/deny/privacy glob matching | `glob` | MIT OR Unlicense | Fast multi-pattern matching |
| `jsonschema` (`0.28`, no default features) | JSON Schema validation for tool args | `valico` | MIT | Matches TS AJV validation |
| `secrecy` (`0.10`) | Redacting secret wrapper (`SecretString`) | custom newtype | MIT OR Apache-2.0 | Zeroizes on drop |
| `zeroize` (`1.8`) | Memory zeroing for secret buffers | manual volatile write | MIT OR Apache-2.0 | Required by `secrecy` |

## Phase 4 Approved Set

| Crate | Purpose | Alternatives Considered | License | Notes |
|---|---|---|---|---|
| `ignore` (`0.4`) | Gitignore-aware parallel directory walker | `walkdir` | Unlicense OR MIT | Ripgrep's directory walker |
| `zip` (`2.2`, `deflate`, no default features) | OOXML archive read/write (`.docx`/`.pptx`/`.xlsx`) | `async_zip` | MIT | Pure Rust |
| `quick-xml` (`0.37`) | Streaming XML reader/writer for OOXML | `roxmltree` | MIT | Low allocation |

## Phase 5 Approved Set

| Crate | Purpose | Alternatives Considered | License | Notes |
|---|---|---|---|---|
| `tokio-tungstenite` (`0.26`) | Async WebSocket client for CDP browser control | `chromiumoxide` | MIT | Thin, low-overhead CDP transport |

## Phase 8 Approved Set

| Crate | Purpose | Alternatives Considered | License | Notes |
|---|---|---|---|---|
| `axum` (`0.8`) | Deterministic local fixture web servers for evals | `actix-web`, `warp` | MIT | Built on `tokio`/`hyper`/`tower` already in `Cargo.lock` |





