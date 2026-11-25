# Mistral API Verification Notes (`plan-mistral.md` Phase 0)

> Status: **PARTIAL** — Codebase mapping (Q8), `/v1/models`, `401`, and `429` error shapes verified live; `/v1/chat/completions` live round-trip hit account rate limit (`429`, `code: "1300"`).

## 1. Confirmed Codebase Mapping (Q8)

Actual repository paths mapped against `plan-mistral.md` §2.1:

| Plan Path | Actual Path in Repo | Current Symbol(s) | Notes |
|---|---|---|---|
| `packages/shared/src/provider.ts` | `packages/shared/src/types/adapter.ts` | `ModelAdapter`, `ModelCaps`, `ChatRequest`, `ChatChunk`, `ChatUsage` | Extend/refactor in Phase 1; also `message.ts`, `config.ts`, `tool.ts` |
| `packages/core/src/providers/ollama/OllamaAdapter.ts` | `packages/core/src/adapters/ollama.ts` | `OllamaAdapter` | Currently uses `fetch` directly |
| `packages/core/src/providers/gemini/GeminiAdapter.ts` | `packages/core/src/adapters/gemini.ts` | `GeminiAdapter`, `GeminiRateLimiter` | Uses `@google/genai` + `PrivacyGate` |
| `packages/core/src/providers/capabilities.ts` | `packages/core/src/adapters/probe.ts` | Capability probing helpers | Integrates with `config/models.toml` |
| `packages/cli` adapter factory | `packages/cli/src/ui/adapter-factory.ts` | `createAdapter()` | Dispatches `gemini` vs `ollama` |
| `AgentLoop` | `packages/core/src/loop/index.ts` | `AgentLoop` | Consumes `ModelAdapter` |
| `ContextManager` / `ContextBudgeter` | `packages/core/src/context/manager.ts`, `budget.ts` | `ContextManager`, `ContextBudgeter` | `DEFAULT_BUDGETS` in `budget.ts` |
| `ModelScheduler` | `packages/core/src/models/scheduler.ts` | `ModelScheduler` | `isCloudModel()` currently checks `gemini:`, `google:`, `cloud:`, `anthropic:`, `openai:` — needs `mistral:` |
| `PrivacyGate` | `packages/core/src/privacy/index.ts` | `PrivacyGate` | Enforces fail-closed cloud checks |
| Config loader | `packages/core/src/config/index.ts` | Config TOML + Zod loader | Loads `config/*.toml` and `~/.fam/*.toml` |

## 2. Live API Verification Findings (T01)

Verified against `https://api.mistral.ai/v1`:

- [x] **Model list** (`GET /v1/models`): HTTP `200`, returned **51 models**. Confirmed `-latest` aliases and metadata:
  - `codestral-latest` -> `codestral-2508` (`max_context_length: 256000`, `function_calling: true`)
  - `ministral-14b-latest` (`262144`, `vision: true`), `ministral-8b-latest` (`262144`), `ministral-3b-latest` (`131072`)
- [x] **Invalid key (`401`)**: HTTP `401`, JSON body `{"detail":"Invalid API Key"}`.
- [x] **Rate limit (`429`)**: HTTP `429`, JSON body `{"object":"error","message":"Rate limit exceeded","type":"rate_limited","param":null,"code":"1300","raw_status_code":429}` (note: `Retry-After` header was not present on `code: "1300"`, so exponential backoff + jitter handles retries).
- [~] **Plain chat / Streaming / Tool round trip / Parallel tools / JSON-schema**: Live `POST /v1/chat/completions` returned `429` (`code: "1300"`) on the test key; all request/response shapes are covered by contract tests against `mock-mistral-server.ts`.
