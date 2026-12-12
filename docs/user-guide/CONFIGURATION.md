# Configuration

HER uses layered TOML configuration (`crates/her-config/src/lib.rs`) merged in order:
1. Bundled defaults (`config/default.toml`, `config/models.toml`, `config/policy.toml`, `config/servers.toml`)
2. Global user directory (`~/.her/*.toml`)
3. Project directory (`./.her/*.toml`, falling back to legacy `./.aanya/*.toml` or `./.fam/*.toml`)
4. Environment variables (`HER_*`, with `AANYA_*` and `FAM_*` fallback)
5. CLI flags (`--model`, `--role`, `--ollama-url`, `--approval-mode`)

Inspect the final effective merged configuration:

```bash
her config show --effective
```

## Key Configuration Files

- `config/default.toml`: `defaultModel` (`"ollama:qwen3.5:4b"`), `defaultRole` (`"assistant"`), `fallbackModel`, `logLevel` (`"info"`), `dataDir` (`"~/.her"`), `maxSteps` (`30`), `maxWallTimeMs` (`300000`).
- `config/models.toml`: Per-model capability declarations (`tools`, `parallelTools`, `vision`, `jsonSchemaFormat`, `maxCtx = 8192`).
- `config/policy.toml`: `allow`, `deny`, `commandPrefixAllowlist` (`git status`, `git diff`, `git log`, `pnpm test`, `npm test`, `cargo test`, `pnpm lint`, `cargo check`), `[policy.toolTierOverrides]`, and `[system]` `denylistApps` / `denylistWindowClasses`.
- `config/servers.toml`: External stdio MCP server definitions (e.g. `[servers.browser]`). Override locally without modifying tracked files by copying `config/servers.local.toml.example` to `~/.her/servers.toml`.

## Key Environment Variables

| Variable | Fallback | Purpose |
|---|---|---|
| `OLLAMA_HOST` | `127.0.0.1:11434` | Local Ollama endpoint |
| `HER_EMAIL_FIXTURE` | `AANYA_EMAIL_FIXTURE`, `FAM_EMAIL_FIXTURE` | JSON file path for `FixtureMailboxBackend` |
| `HER_ANARC_CTL` | `AANYA_ANARC_CTL`, `FAM_ANARC_CTL` | Custom path to `anarc-ctl` binary |
| `HER_WRITE_ROOTS` | `AANYA_WRITE_ROOTS`, `FAM_WRITE_ROOTS` | Additional authorized write roots |
| `HER_DATA_DIR` | `AANYA_DATA_DIR`, `FAM_DATA_DIR` | Override data/config directory |
| `HER_LOG_LEVEL` | `AANYA_LOG_LEVEL`, `RUST_LOG` | Logging filter |
