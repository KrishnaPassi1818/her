# Output Modes & Diagnostics (`--quiet`, `--verbose`, `--debug`, `--no-log`)

Aanya provides structured CLI observability tailored for both scripts and interactive debugging (`crates/aanya-cli/src/main.rs`, `crates/aanya-trace/src/lib.rs`).

## Modes

| Flag | Behaviour |
|---|---|
| *(default)* | Prints clean tool steps when tools execute, followed by the assistant response |
| `-q` / `--quiet` | Suppresses intermediate tool banners and streams only the final answer and critical errors |
| `-v` / `--verbose` | Prints active goal, live tool calls, secret-redacted arguments, tool timing/status, and `[done]` summary |
| `--debug` | Adds detailed event IDs, model metadata (`max_ctx`), token totals, and sanitized diagnostic context |
| `--no-log` | Suppresses persistence of normal prompts, chunks, and tool outputs under `~/.aanya/traces`, while **still writing** security audit events (`Permission`, `Error`, `Escalate`) |

## Secret Redaction & Trace Schema

`JsonlTracer` writes ISO-8601 UTC JSONL events (`step_id`, `tool_name`, `duration_ms`, `status`, `retry_count`, `correlation_id`) through `redact_secrets`, scrubbing Bearer tokens, API keys, passwords, and secrets before writing to stdout or disk. Replay trace files anytime:

```bash
aanya trace replay ~/.aanya/traces/<session-id>/<run-id>.jsonl
aanya trace stats  ~/.aanya/traces/<session-id>/<run-id>.jsonl
```
