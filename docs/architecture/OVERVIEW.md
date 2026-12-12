# HER Architecture Overview

## System Diagram

```
  CLI (`her`, `fam` shim) / TUI (`her-tui`)
                    │
                    ▼
          Session Actor (`her-agent`)
     ┌──────────────┼──────────────────────┐
     ▼              ▼                      ▼
Provider       Policy & Confinement   Tool Registry (`her-tools`)
(`her-provider`) (`her-policy`)   ├── FS & Undo (`her-tools-fs`)
Ollama /qwen3.5    5 tiers, argv      ├── Search/Git/Code (`her-tools-*`)
(think isolation,  allowlist,         ├── Shell/DB/Office (`her-sandbox-core`)
 arg repair)       write-roots        ├── Browser (`her-browser`, `thirtyfour`)
                                      ├── Email (`her-tools-email`)
                                      ├── Desktop (`her-desktop-core`, `her-platform`)
                                      └── MCP Stdio Client (`her-mcp`)
```

## Workspace Crates

| Layer | Crates | Responsibility |
|---|---|---|
| Core Contracts | `her-types`, `her-config`, `her-trace`, `her-sys` | IDs, events, errors, layered TOML config, redacted JSONL traces |
| Provider & Context | `her-provider`, `her-context`, `her-memory` | Ollama HTTP stream, tool-call repair, token budget, SQLite WAL memory |
| Security & Sandbox | `her-policy`, `her-sandbox-core` (`crates/her-sandbox`) | 5-tier gate, privacy tainting, `cap-std` `WorkspaceRoot`, `SafePath`, `bwrap` |
| Agent Runtime | `her-agent`, `her-session`, `her-tools` | Explicit FSM loop, checkpoints, stuck/loop guard, `Session` API |
| Tooling | `her-tools-{fs,search,shell,git,code,web,db,office,email}`, `her-browser`, `her-desktop-core`, `her-mcp` | In-process native domain tools + MCP bridge |
| MCP Servers | `servers/fs` (`her-fs`), `servers/sandbox` (`her-sandbox`), `servers/desktop` (`her-desktop`) | Standalone MCP stdio server binaries |
| Frontends & QA | `her-cli`, `her-tui`, `her-eval`, `her-testkit`, `xtask` | CLI, TUI, `axum` fixture server, 30+6 & 64-task eval suites, CI |

## Data Flow per Turn

1. Frontend sends `SessionCommand::UserInput` into `Session`.
2. `AgentLoop` assembles stable system prompt + role + model profile (`qwen35.md`) + active workspace root context, and selects relevant tools via `ToolRegistry::retrieve`.
3. `ContextManager` packs messages within `max_ctx` (default `8192`) and streams responses from `OllamaProvider`.
4. `execute_tool_call_with_approval` repairs tool names/arguments, validates JSON Schema, checks `PermissionGate`, emits `AgentEvent::ApprovalRequest` if `requires_prompt`, enforces timeout/cancellation, and returns bounded, untrusted-wrapped output.
5. `CheckpointManager` snapshots mutated paths before FS writes so `/undo` or `fs_undo` can restore prior state cleanly.
