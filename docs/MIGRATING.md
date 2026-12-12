# Migrating from Legacy TypeScript `fam` to Rust `fam` (`R-P10-05`)

The Rust `fam` binary reads existing `~/.fam/` TOML configs, JSONL traces, and SQLite memory databases (`~/.fam/db/memory.sqlite`) directly.

## Importing Legacy Data

```bash
# Preview migration without modifying files
fam migrate --from ~/.fam-legacy --to ~/.fam --dry-run

# Perform migration (creates a .bak backup before overwriting memory.sqlite)
fam migrate --from ~/.fam-legacy --to ~/.fam
```

## Notes
- `fam migrate` is idempotent and verifies `memory.sqlite` readability after copying.
- Legacy Node packages (`@fam/core`, `@fam/cli`, `@fam/mcp-host`, `@fam/shared`) are deprecated and removed in `rust/P10-cutover`.
