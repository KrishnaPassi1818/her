# CLI Reference

Observed from `her --help`:

```text
Usage: her [OPTIONS] [PROMPT] [COMMAND]
```

## One-Shot Execution Options

- `[PROMPT]` or `-p, --print <PRINT_PROMPT>`: run a single headless prompt turn
- `--output-format <OUTPUT_FORMAT>`: `text` (default), `json`, `stream-json`
- `-q, --quiet`: final response and critical errors only
- `-v, --verbose`: live tool calls, redacted arguments, durations, and verification summary
- `--debug`: developer diagnostics, internal event IDs, and sanitized protocol info
- `--no-log`: suppress non-security trace persistence (`~/.her/traces`), retaining security audit events (`Permission`, `Error`, `Escalate`)
- `--model <MODEL>`: model reference override (e.g. `ollama:qwen3.5:4b`)
- `--role <ROLE>`: role override (`assistant`, `coder`, `router`)
- `--local-only`: disable non-local cloud providers
- `--ollama-url <OLLAMA_URL>`: override Ollama server URL
- `--approval-mode <APPROVAL_MODE>`: `default`, `accept-edits`, `plan`, or `bypass-safe`

## Subcommands

| Subcommand | Description |
|---|---|
| `her doctor [--json]` | Check OS, Ollama, GPU, Chrome/Chromium/Brave WebDriver, `bwrap`, config, fixture server smoke, and terminal dry check |
| `her tools list [--json]` | List all registered tools, aliases, risk tiers (`T0`–`T4`), and descriptions |
| `her bench run [--suite her\|ax] [--split primary\|holdout\|all]` | Execute the HER 30+6 or 72-task AX benchmark suite against Ollama |
| `her bench-ax [--split dev\|val\|holdout\|all]` | Run the AX live benchmark runner |
| `her test [--layer all\|L0..L6]` | Run `scripts/run-all-tests.sh` layered test suites |
| `her config show --effective` | Print merged JSON configuration |
| `her trace replay\|stats <FILE>` | Inspect JSONL session traces |
| `her memory list\|search --db <PATH>` | Inspect SQLite memory store |
| `her checkpoint` / `her replay` | Manage checkpoints and dry-run replay traces |
| `her panic [--resume]` | Engage or clear the global `pause_all` kill switch |
| `her migrate [--from <SRC> --to <DST>] [--dry-run]` | Migrate legacy `~/.aanya`/`~/.fam` and XDG `aanya` directories safely to HER |
| `her completions <bash\|zsh\|fish>` | Print shell completion script |

Running `her` with no subcommand or prompt attempts to launch the sibling `her-tui` binary (using direct argv spawning without `sh -c`).

## Legacy Alias

The optional `aanya` shim forwards all CLI flags and subcommands cleanly to `her` for transition compatibility.
