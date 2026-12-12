# Aanya Architecture Overview

## System Diagram

```
  CLI (`aanya`, `fam` shim) / TUI (`aanya-tui`)
                    │
                    ▼
          Session Actor (`aanya-agent`)
     ┌──────────────┼──────────────────────┐
     ▼              ▼                      ▼
Provider       Policy & Confinement   Tool Registry (`aanya-tools`)
(`aanya-provider`) (`aanya-policy`)   ├── FS & Undo (`aanya-tools-fs`)
Ollama /qwen3.5    5 tiers, argv      ├── Search/Git/Code (`aanya-tools-*`)
(think isolation,  allowlist,         ├── Shell/DB/Office (`aanya-sandbox-core`)
 arg repair)       write-roots        ├── Browser (`aanya-browser`, `thirtyfour`)
                                      ├── Email (`aanya-tools-email`)
                                      ├── Desktop (`aanya-desktop-core`, `aanya-platform`)
                                      └── MCP Stdio Client (`aanya-mcp`)
```

## Workspace Crates

| Layer | Crates | Responsibility |
|---|---|---|
| Core Contracts | `aanya-types`, `aanya-config`, `aanya-trace`, `aanya-sys` | IDs, events, errors, layered TOML config, redacted JSONL traces |
| Provider & Context | `aanya-provider`, `aanya-context`, `aanya-memory` | Ollama HTTP stream, tool-call repair, token budget, SQLite WAL memory |
| Security & Sandbox | `aanya-policy`, `aanya-sandbox-core` (`crates/aanya-sandbox`) | 5-tier gate, privacy tainting, `cap-std` `WorkspaceRoot`, `SafePath`, `bwrap` |
| Agent Runtime | `aanya-agent`, `aanya-session`, `aanya-tools` | Explicit FSM loop, checkpoints, stuck/loop guard, `Session` API |
| Tooling | `aanya-tools-{fs,search,shell,git,code,web,db,office,email}`, `aanya-browser`, `aanya-desktop-core`, `aanya-mcp` | In-process native domain tools + MCP bridge |
| MCP Servers | `servers/fs` (`aanya-fs`), `servers/sandbox` (`aanya-sandbox`), `servers/desktop` (`aanya-desktop`) | Standalone MCP stdio server binaries |
| Frontends & QA | `aanya-cli`, `aanya-tui`, `aanya-eval`, `aanya-testkit`, `xtask` | CLI, TUI, `axum` fixture server, 30+6 & 64-task eval suites, CI |

## Data Flow per Turn

1. Frontend sends `SessionCommand::UserInput` into `Session`.
2. `AgentLoop` assembles stable system prompt + role + model profile (`qwen35.md`) + active workspace root context, and selects relevant tools via `ToolRegistry::retrieve`.
3. `ContextManager` packs messages within `max_ctx` (default `8192`) and streams responses from `OllamaProvider`.
4. `execute_tool_call_with_approval` repairs tool names/arguments, validates JSON Schema, checks `PermissionGate`, emits `AgentEvent::ApprovalRequest` if `requires_prompt`, enforces timeout/cancellation, and returns bounded, untrusted-wrapped output.
5. `CheckpointManager` snapshots mutated paths before FS writes so `/undo` or `fs_undo` can restore prior state cleanly.
