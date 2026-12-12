# Model Providers (`ollama`, `gemini`, `mistral`)

`fam` routes model calls through a unified `ProviderAdapter` interface (`packages/core/src/providers/`), allowing seamless switching between local models via Ollama and cloud models via Gemini or the Mistral API.

## Quickstart (Mistral)

1. Export your API key (never commit keys or put them in TOML files):
   ```bash
   export MISTRAL_API_KEY="your-key-here"
   ```
2. Verify connectivity and available models:
   ```bash
   fam providers list
   fam providers test mistral
   fam doctor
   ```
3. Run with Mistral:
   ```bash
   fam --provider mistral "Summarize the repository structure"
   fam --model mistral:mistral-large-latest "Review this architecture"
   ```

## Model References

Canonical format is `provider:model`, parsed on the **first colon only** so Ollama tags remain intact:
- `ollama:qwen3.5:4b` -> provider `ollama`, model `qwen3.5:4b`
- `mistral:mistral-small-latest` -> provider `mistral`, model `mistral-small-latest`
- `gemini:gemini-2.5-flash` -> provider `gemini`, model `gemini-2.5-flash`
- Bare names like `qwen3.5:4b` resolve to `ollama` for backward compatibility.

## Switching Mid-Session

In the TUI:
- `/provider [local|mistral|auto]` — switches routing mode at the next turn boundary.
- `/model <provider:model>` — overrides the active role's model at the next turn boundary.
- `/models` — lists configured local and cloud models with `⌂` (local) / `☁` (cloud) badges.

When switching from a large-window cloud model to a smaller local model (e.g. `4096` tokens), `ContextManager.prepareForModelSwitch()` automatically runs stubbing/compaction/truncation before continuing.

## Configuration

See [config/providers.toml](file:///home/krishna/Projects/harness/config/providers.toml) and [config/routing.toml](file:///home/krishna/Projects/harness/config/routing.toml).
