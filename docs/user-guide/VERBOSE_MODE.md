# Output Modes & Diagnostics (`--quiet`, `--verbose`, `--debug`, `--no-log`)

HER provides structured CLI observability tailored for both scripts and interactive debugging (`crates/her-cli/src/main.rs`, `crates/her-trace/src/lib.rs`).

## Modes

| Flag | Behaviour |
|---|---|
| *(default)* | Prints clean tool steps when tools execute, followed by the assistant response |
| `-q` / `--quiet` | Suppresses intermediate tool banners and streams only the final answer and critical errors |
| `-v` / `--verbose` | Prints active goal, live tool calls, secret-redacted arguments, tool timing/status, and `[done]` summary |
| `--debug` | Adds detailed event IDs, model metadata (`max_ctx`), token totals, and sanitized diagnostic context |
| `--no-log` | Suppresses persistence of normal prompts, chunks, and tool outputs under `~/.her/traces`, while **still writing** security audit events (`Permission`, `Error`, `Escalate`) |

## Secret Redaction & Trace Schema

`JsonlTracer` writes ISO-8601 UTC JSONL events (`step_id`, `tool_name`, `duration_ms`, `status`, `retry_count`, `correlation_id`) through `redact_secrets`, scrubbing Bearer tokens, API keys, passwords, and secrets before writing to stdout or disk. Replay trace files anytime:

```bash
her trace replay ~/.her/traces/<session-id>/<run-id>.jsonl
her trace stats  ~/.her/traces/<session-id>/<run-id>.jsonl
```
