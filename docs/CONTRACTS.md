# `fam` Frozen Contracts (R-P0-01, Rust Migration Baseline)

> Generated during Phase 0 (`R-P0-01`) from `packages/shared/src/types/*`, `packages/cli/src/*`, `packages/core/src/*`, `config/*.toml`, and `crates/fam-tui`.
> Any intentional deviation in Rust must be recorded in `docs/PARITY-DIFFS.md`.

---

## 1. Core Domain Types (`packages/shared/src/types/`)

### 1.1 Messages & Parts (`message.ts`)
- `Part`: discriminated union on `type`:
  - `{ type: "text", text: string }`
  - `{ type: "image", mimeType: string, data: string }` (base64)
- `ToolCall`: `{ id: string, name: string, args: Record<string, unknown> }`
- `ToolResult`: `{ callId: string, name: string, content: string, isError?: boolean, taint?: "normal" | "local_only", normalized?: Record<string, unknown> }`
- `Message`: discriminated union on `role`:
  - `{ role: "system", content: string }`
  - `{ role: "user", content: string, parts?: Part[] }`
  - `{ role: "assistant", content: string, toolCalls?: ToolCall[] }`
  - `{ role: "tool", callId: string, name: string, content: string, isError?: boolean }`

### 1.2 Tools & Tiers (`tool.ts`, `execution.ts`)
- `ToolTier`: `0 | 1 | 2 | 3 | 4`
  - `0`: read-only
  - `1`: workspace write (auto-backup, undo-able)
  - `2`: outside-workspace write / overwrite docs / trash (prompt)
  - `3`: shell / install / process control (prompt command preview)
  - `4`: destructive / irreversible (typed confirmation; `admin` never auto-approved)
- `ToolAnnotations`: `{ readOnlyHint?: boolean, destructiveHint?: boolean, idempotentHint?: boolean, openWorldHint?: boolean }`
- `ToolDescriptor`: `{ name: string, alias: /^[a-zA-Z0-9_]{1,64}$/, description: string, shortDescription?: string, inputSchema: object, annotations: ToolAnnotations, category: string, toolGroup?: string, taintedOutput?: boolean, tier: ToolTier, timeoutMs: number, embedding?: number[] }`
- `NormalizedToolResult`: `{ execution_id, task_id, tool, status ("pending"|"running"|"succeeded"|"failed"|"approval_required"|"cancelled"|"timed_out"), arguments, result, error, duration_ms, verified }`

### 1.3 Providers (`provider.ts`)
- `ProviderId`: `"ollama" | "gemini" | "mistral"` (cloud providers behind `cloud-providers` feature in Rust, off by default per M3)
- `ProviderKind`: `"local" | "cloud"`
- `ModelRef`: `{ provider: ProviderId, model: string, raw: string }` (bare model names default to `ollama`)
- `ModelCapabilities`: `{ contextWindow: number, maxOutput: number, tools: boolean, parallelTools: boolean, jsonSchema: boolean, streaming: boolean, vision: boolean, placement?: "gpu" | "cpu" | "remote" }`
- `ProviderErrorCode`: `"AUTH" | "RATE_LIMIT" | "QUOTA" | "CONTEXT_LENGTH" | "SERVER" | "NETWORK" | "TIMEOUT" | "BAD_REQUEST" | "UNKNOWN"`

---

## 2. TUI ↔ Core IPC Protocol (`packages/cli/src/ui/types.ts`, NDJSON)

### 2.1 Core → TUI (`ToTuiMessage`)
- `init`: `{ type: "init", model, max_ctx, tier, is_local, cwd, role }`
- `message`: `{ type: "message", id, role, content, model? }`
- `chunk`: `{ type: "chunk", delta, tokens_per_sec? }`
- `tool_call`: `{ type: "tool_call", id, name, args }`
- `tool_result`: `{ type: "tool_result", call_id, is_error, content, duration_ms? }`
- `status`: `{ type: "status", used_tokens, tokens_per_sec?, model?, max_ctx?, tier?, is_local?, cwd? }`
- `warning`: `{ type: "warning", message }`
- `approval_request`: `{ type: "approval_request", id, tool_name, args, tier, reason? }`
- `finish`: `{ type: "finish", response, total_tokens }`
- `error`: `{ type: "error", message }`
- `clear`: `{ type: "clear" }`
- `exit`: `{ type: "exit" }`

### 2.2 TUI → Core (`FromTuiMessage`)
- `user_input`: `{ type: "user_input", text }`
- `approval_decision`: `{ type: "approval_decision", request_id, decision, edited_args? }`
- `interrupt`: `{ type: "interrupt" }`
- `exit`: `{ type: "exit" }`

*(Note: in Rust M1/P7, `fam-tui` communicates with `fam-agent` in-process via typed channels while preserving `--output-format stream-json` for headless scripting.)*

---

## 3. Configuration Files (`config/*.toml`, `packages/shared/src/types/config.ts`)

Layered precedence: `bundled defaults` → `~/.fam/*.toml` → `./.fam/*.toml` → environment variables (`FAM_DEFAULT_MODEL`, `FAM_DEFAULT_ROLE`, `FAM_LOG_LEVEL`, `FAM_FALLBACK_MODEL`, `FAM_DATA_DIR`) → CLI flags.

- `default.toml` (`[general]`): `defaultModel`, `defaultRole`, `fallbackModel`, `logLevel`, `dataDir`, `maxSteps`, `maxWallTimeMs`
- `models.toml` (`[models.<alias>]`): `provider`, `model`, `placement`, `numCtx`, `numGpu?`, `keepAlive`, `temperature`, `caps.{tools, parallelTools, vision, jsonSchemaFormat, maxCtx}`
- `policy.toml` (`[policy]`): `allow[]`, `deny[]`, `commandPrefixAllowlist[]`, `toolTierOverrides`
- `privacy.toml` (`[privacy]`): `localOnlyPaths[]`, `secretRegexes[]`, `failClosed`
- `providers.toml` (`[providers.{ollama,mistral,gemini}]`, `[limits]`, `[prices]`): base URLs, API key env var names, timeouts, retries, rate limits
- `routing.toml` (`[routing]`): `mode` (`"local"|"mistral"|"auto"`), `defaultChain[]`, `rules[]`, `local.*`, `mistral.*`, `auto.*`
- `servers.toml` (`[servers.<name>]`): `transport` (`"stdio"|"http"`), `command?`, `args[]`, `env{}`, `url?`, `headers{}`, `autoStart`, `enabled`, `toolGroup?`

---

## 4. MCP Servers & Tool Namespacing (`config/servers.toml`)

- **Rust MCP servers**:
  - `fs` (`fam-fs`): `list_dir`, `file_info`, `read_file`, `glob`, `grep`, `apply_edit`, `write_file`, `move`, `trash`, `repo_map`
  - `sandbox` (`fam-sandbox`): `run_command`, `run_code`, `run_python`, `run_node`, `process_status`
  - `desktop` (`fam-desktop`, `toolGroup = "desktop.apps"`): `apps_list`, `apps_search`, `app_open`, `open_url`, `windows_list`, `system_info`
- **TS MCP servers** (migration targets for P4–P5):
  - `office` (`servers/office`): `docx_read`, `xlsx_describe`, `xlsx_read_range`, `xlsx_query_sql`, `pptx_read`, `pdf_read`, `xlsx_write_cells`, `xlsx_add_formula`, `xlsx_add_sheet`, `xlsx_create_from_csv`, `docx_replace_text`, `docx_insert_paragraph`, `docx_add_table`, `docx_create_from_markdown`, `docx_apply_template`, `pptx_create`, `pptx_add_slide`, `libreoffice_convert`, `libreoffice_recalc`, `libreoffice_render_preview`, `libreoffice_uno_run`
  - `web` (`servers/web`): `web_search`, `fetch_markdown`, `fetch_many`, `http_request`
  - `code` (`servers/code`): `diagnostics`, `definition`, `references`, `symbols`, `format`, `lint`, `typecheck`, `build`, `test_run`, `test_coverage_report`
  - `git` (`servers/git`): `status`, `diff`, `log`, `show`, `blame`, `add`, `commit`, `branch`, `switch`, `stash`, `restore`, `tag`, `merge`, `rebase`, `worktree`, `bisect` (remote ops blocked)
  - `browser` (`anarc-ctl mcp` / `packages/browser`): CDP + accessibility/DOM ref interaction

---

## 5. CLI Subcommands & Flags (`packages/cli/src/bin/fam.ts`)

- Root interactive / headless: `fam [-p, --print] [--output-format text|json|stream-json] [--model <ref>] [--role <role>] [--local-only] [--provider <mode>] [--system <text>] [--append-system <text>] [--system-file <path>] [--answers <json>] [--max-turns <n>] [--allowed-tools <list>] [--resume <id>]`
- Subcommands:
  - `fam doctor [--json]`
  - `fam panic [--resume] [--reason <text>]`
  - `fam replay <run>`
  - `fam trace stats <run> [--json]`
  - `fam eval [--suite <name>] [--task <id>] [--local-only] [--model <ref>]`
  - `fam improve [--dry-run] [--auto-accept] [revert <runId>]`
  - `fam mcp list|add|remove|test`
  - `fam memory list|search|forget|export|import|wipe`
  - `fam providers list|test`
  - `fam config show [--effective]`

---

## 6. SQLite Memory Schema (`packages/core/src/memory/db.ts`)

Database path: `~/.fam/db/memory.sqlite` (`PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;`).

- `schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER)`
- `memory (id TEXT PRIMARY KEY, kind TEXT CHECK(kind IN ('semantic','episodic')), text TEXT NOT NULL, tags TEXT, scope TEXT, importance REAL DEFAULT 0.5, privacy TEXT DEFAULT 'normal', source TEXT, created_at INTEGER, last_used_at INTEGER, use_count INTEGER DEFAULT 0, superseded_by TEXT)`
- `sessions (id TEXT PRIMARY KEY, project TEXT, started_at INTEGER, summary TEXT, model_stats TEXT)`
- `memory_vec` (`vec0(id TEXT PRIMARY KEY, embedding FLOAT[768])`) OR fallback `memory_embeddings (id TEXT PRIMARY KEY, embedding BLOB)`
- `memory_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)` — stores `'embedding_model' = 'nomic-embed-text'` (never mixed).

---

## 7. Trace JSONL Format (`packages/core/src/trace/index.ts`)

Location: `~/.fam/traces/<sessionId>/<runId>.jsonl` (or `$FAM_TRACES_DIR`).
Every line is a secret-redacted JSON object (`TraceEvent`):
```json
{
  "id": "<runId>_<seq>",
  "timestamp": "ISO-8601",
  "sessionId": "string",
  "runId": "string",
  "type": "session_start | session_end | prompt | model_call | model_chunk | tool_call | tool_result | permission | route | escalate | compact | error | loop_warning | state_change | plan",
  "data": {}
}
```

---

## 8. `~/.fam/` Directory Layout

```
~/.fam/
├─ *.toml          # User config overrides
├─ blobs/          # Offloaded large tool outputs
├─ traces/         # <sessionId>/<runId>.jsonl
├─ sessions/       # Persisted session transcripts
├─ backups/        # Pre-write file backups & turn checkpoints
├─ db/             # memory.sqlite (+ WAL/SHM)
├─ prompts/        # User prompt overrides
└─ panic.lock      # Global pause_all lock file
```
