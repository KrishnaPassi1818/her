# `fam` — Local-First Rust AI Agent Harness

`fam` is a single-binary Rust AI coding and automation harness designed for local Ollama/Qwen models with strict sandboxing, capability-confined filesystem access, tiered permissions, and deterministic evaluation.

## Quickstart

```bash
# Build the release binary (target/release/fam)
cargo build --release -p fam-cli

# Inspect local environment (OS, Ollama, git, LibreOffice, bubblewrap)
./target/release/fam doctor

# Run headless prompt against local Ollama
./target/release/fam -p "Summarize the workspace" --output-format text

# Inspect effective merged configuration
./target/release/fam config show --effective

# Run layered test suite (L0..L4 deterministic, L5 live Ollama, L6 injection)
./target/release/fam test --layer all

# Run live AX benchmark suite against deterministic local fixture server
./target/release/fam bench-ax --split dev --k 3

# Run full workspace CI checks
cargo xtask ci
```

## Benchmarks (Rust Release vs Legacy TypeScript)

Measured on `AMD Ryzen 7 7435HS`, `23.1 GB RAM`, `Omarchy Linux` ([docs/perf.md](docs/perf.md)):

| Metric | Legacy TS | Rust Release (`fam`) | Improvement |
|---|---:|---:|---|
| Cold start (`fam --version`) | 262.95 ms | **1.81 ms p50** | **145× faster** |
| Idle RSS | 128.8 MB | **14.20 MB** | **89.0% lower** |
| Distribution size | 310 MB `node_modules` + 6 MB `dist` | **8.8 MB** single binary | **97% smaller** |

## Workspace Crate Map

- `crates/fam-types`: Domain IDs, `Message`, `ToolSpec`, `AgentEvent`, `SessionCommand`, `FamError`, JSON Schemas (`schemas/`)
- `crates/fam-config`: Layered TOML configuration (`defaults -> ~/.fam -> ./.fam -> env -> CLI`)
- `crates/fam-trace`: `tracing` + secret-redacted JSONL trace writer/reader
- `crates/fam-sys`: Sole `unsafe`-permitted FFI/syscall boundary (currently 0 `unsafe` blocks)
- `crates/fam-provider`: `Provider` trait, `OllamaProvider`, tool-call repair, `ModelScheduler` (`cloud-providers` feature off by default)
- `crates/fam-context`: Append-only `HistoryStore`, token budgeting, `BlobStore`, deterministic handoff
- `crates/fam-memory`: SQLite WAL memory store, `TodoManager`, `Scratchpad`, `fam migrate`
- `crates/fam-policy`: 5-tier `PermissionGate`, `PrivacyGate`, taint tracking, `SecretValue` (`secrecy`/`zeroize`)
- `crates/fam-sandbox`: `WorkspaceRoot` (`cap-std`), `SafePath`, `run_sandboxed` (process-group kill on timeout, env scrubbing, 256 KB output cap, optional `bwrap --unshare-net` isolation with honest `sandbox_mode` reporting)
- `crates/fam-tools`: `Tool` trait, `ToolRegistry`, panic-isolated execution pipeline
- `crates/fam-tools-{fs,search,shell,git,code,web,db,office}`: In-process native domain tools
- `crates/fam-mcp`, `crates/fam-browser`, `crates/fam-desktop`, `crates/fam-admin`: MCP stdio host, CDP browser + G5 guard, desktop + G4 guard, privileged helper with SHA-256 hash-chained audit
- `crates/fam-agent`, `crates/fam-session`: Explicit state-machine loop, `Session` API, subagents, hooks, fix-loop, turn checkpoints, `SessionJournal`
- `crates/fam-tui`, `crates/fam-cli`: Ratatui TUI & `fam` CLI binary
- `crates/fam-eval`, `crates/fam-improve`: 72-task eval loader, `axum` fixture server, self-improvement loop
- `xtask`: Build, CI, schema, and language-gate runner (`cargo xtask ci`)
