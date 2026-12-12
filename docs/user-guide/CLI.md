# CLI Reference

Observed from `aanya --help`:

```text
Usage: aanya [OPTIONS] [PROMPT] [COMMAND]
```

## One-Shot Execution Options

- `[PROMPT]` or `-p, --print <PRINT_PROMPT>`: run a single headless prompt turn
- `--output-format <OUTPUT_FORMAT>`: `text` (default), `json`, `stream-json`
- `-q, --quiet`: final response and critical errors only
- `-v, --verbose`: live tool calls, redacted arguments, durations, and verification summary
- `--debug`: developer diagnostics, internal event IDs, and sanitized protocol info
- `--no-log`: suppress non-security trace persistence (`~/.aanya/traces`), retaining security audit events (`Permission`, `Error`, `Escalate`)
- `--model <MODEL>`: model reference override (e.g. `ollama:qwen3.5:4b`)
- `--role <ROLE>`: role override (`assistant`, `coder`, `router`)
- `--local-only`: disable non-local cloud providers
- `--ollama-url <OLLAMA_URL>`: override Ollama server URL
- `--approval-mode <APPROVAL_MODE>`: `default`, `accept-edits`, `plan`, or `bypass-safe`

## Subcommands

| Subcommand | Description |
|---|---|
| `aanya doctor [--json]` | Check OS, Ollama, GPU, Chrome/Chromium/Brave WebDriver, `bwrap`, config, fixture server smoke, and terminal dry check |
| `aanya tools list [--json]` | List all registered tools, aliases, risk tiers (`T0`–`T4`), and descriptions |
| `aanya bench run [--suite aanya\|ax] [--split primary\|holdout\|all]` | Execute the Aanya 30+6 or 72-task AX benchmark suite against Ollama |
| `aanya bench-ax [--split dev\|val\|holdout\|all]` | Run the AX live benchmark runner |
| `aanya test [--layer all\|L0..L6]` | Run `scripts/run-all-tests.sh` layered test suites |
| `aanya config show --effective` | Print merged JSON configuration |
| `aanya trace replay\|stats <FILE>` | Inspect JSONL session traces |
| `aanya memory list\|search --db <PATH>` | Inspect SQLite memory store |
| `aanya checkpoint` / `aanya replay` | Manage checkpoints and dry-run replay traces |
| `aanya panic [--resume]` | Engage or clear the global `pause_all` kill switch |
| `aanya migrate --from <SRC> --to <DST> [--dry-run]` | Migrate legacy `~/.fam` data to `~/.aanya` |
| `aanya completions <bash\|zsh\|fish>` | Print shell completion script |

Running `aanya` with no subcommand or prompt attempts to launch the sibling `aanya-tui` binary (using direct argv spawning without `sh -c`).

## Legacy Alias

The `fam` shim forwards all CLI flags and subcommands cleanly to `aanya` for transition compatibility.
