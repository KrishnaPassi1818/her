# Privacy and Data Egress

## Local vs. Cloud Providers

- **Local (`kind: "local"`)**: `ollama` (including `nomic-embed-text` embeddings, `qwen2.5:1.5b` router/compactor, `qwen3.5:4b`, `qwen2.5-coder:7b`). Prompts and embeddings never leave the machine.
- **Cloud (`kind: "cloud"`)**: `gemini`, `mistral`. Prompts, tool descriptions, and non-tainted tool results are transmitted to the respective provider API when selected.

## Controls

1. **`--local-only`**: Disables all cloud providers (`gemini` and `mistral`) at startup and blocks `/provider mistral` or `/model mistral:...` mid-session.
2. **`PrivacyGate`**: Scans both raw messages and the final translated outbound payload before any cloud request. Any `local_only` path (`**/.env*`, `**/secrets/**`, `**/*.pem`, `**/*.key`, `**/.git/**`), tainted session state, or detected secret (`AIza...`, `sk-...`, `ghp_...`, `Bearer ...`, `MISTRAL_API_KEY=...`) is blocked fail-closed.
3. **Secret Redaction**: `redactSecrets()` and `redactMistralSecrets()` strip API keys and Bearer tokens from logs, traces (`Tracer`), and error messages.
4. **Budgets**: `[limits]` in `config/providers.toml` enforces `max_cloud_tokens_per_session`, `max_cloud_requests_per_minute`, and `warn_at_percent`.

## Provider Account Settings

`fam` cannot enforce server-side retention policies. Review your Mistral console data-retention / training opt-out settings before sending sensitive codebases.
