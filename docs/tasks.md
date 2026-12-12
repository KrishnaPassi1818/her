# Tasks

Legend: `[ ]` todo · `[~]` in progress (add agent id) · `[x]` done · `[!]` blocked
Lane: A core, B rust, C office/web, D cli, E prompts/evals, F mcp-host
Each task: ID · lane · deps · deliverable · acceptance (AC).

## Phase 0: Foundations and prompt analysis

- [x] **T0.1** · A · none · Monorepo scaffold: pnpm workspace, tsconfig base (strict, ESM), eslint, prettier, vitest, cargo workspace, CI script (`pnpm ci` = lint+typecheck+test+cargo check).
  AC: `pnpm ci` passes on a clean checkout.
- [x] **T0.2** · A · T0.1 · `packages/shared` contracts: Message, ToolCall, ToolResult, ToolDescriptor, ModelAdapter, ChatRequest/Chunk, Config schemas (zod), error classes, logger, token-count util.
  AC: types exported, unit tests for schema parsing, ADR "contracts frozen v1".
- [x] **T0.3** · D · T0.1 · `fam doctor`: detect OS/shell, Node, Rust, Ollama (version, pulled models), GPU/VRAM via `nvidia-smi`, `soffice`, git, `GEMINI_API_KEY`.
  AC: prints pass/warn/fail table, JSON output with `--json`. Record the actual report in PROGRESS.md. **Resolve the PRD open questions.**
- [x] **T0.4** · A · T0.2 · Config loader: `~/.fam/` layout creation, TOML parse and zod validation, defaults from `config/*.toml`, env overrides.
  AC: missing files create defaults, invalid files give readable errors.
- [x] **T0.5** · E · none · **Analyze `docs/reference/prompt.md`**. Read the whole file. Produce `docs/reference/prompt-analysis.md` with (a) estimated total token count, (b) a section inventory table: `# | section title/summary | tokens | KEEP/ADAPT/DROP | reason`, (c) a list of behavioral rules worth keeping grouped by theme (tone, formatting, ambiguity handling, honesty, safety, tool etiquette, injection handling, search/citation, code conventions), (d) a list of vendor-specific items that must be dropped (identity, product features, tool names/syntax, model names, cutoff claims), (e) notes on anything that conflicts with `core.md` rules.
  AC: every section of the file appears in the inventory. No verbatim copy of more than a short phrase.
- [x] **T0.6** · E · T0.5 · Write `prompts/core.md` (harness rules: tool protocol, untrusted-data rule, parallel-call guidance, ask-vs-act, safety), ≤ 300 tokens, with a front-matter budget.
  AC: token test passes.
- [x] **T0.7** · E · T0.5, T0.6 · Distill and write `prompts/roles/assistant.full.md` (≤ 4000 tok), `assistant.medium.md` (≤ 600), `coder.full.md`, `coder.medium.md` (≤ 600), `router.min.md` (≤ 150, rigid JSON output), plus model profiles `prompts/profiles/{qwen35,qwen,qwen-coder,gemini}.md` (≤ 150 each).
  AC: neutral identity only (test greps for vendor names), token budgets enforced by a test, rewritten in own words, most important rules first.
- [x] **T0.8** · E · T0.7 · Prompt budget test and linter script (`pnpm prompts:check`): counts tokens, checks front-matter, and greps for banned identity strings.
  AC: runs in CI.
- [x] **T0.9** · A · T0.2 · ADR: freeze MCP tool-name conventions, alias rules, and annotation usage. Add fixtures for a fake MCP server used in tests.
  AC: `docs/DECISIONS.md` created, fixture server runs.

**Phase 0 gate**: see plan.md.

## Phase 1: Adapters, loop, CLI MVP

- [x] **T1.1** · A · T0.2 · Ollama adapter: streaming `/api/chat`, `num_ctx`/`num_gpu`/`keep_alive`/`format` options, synthetic call IDs, usage stats, abort, model warm/unload, tool-call text fallback parser.
  AC: unit tests with a mocked server; `@live` test against real Ollama.
- [x] **T1.2** · A · T0.2 · Gemini adapter: `@google/genai`, `systemInstruction`, function calling (single and parallel), usage, 429 backoff plus rate limiter, model name from config.
  AC: mocked tests; `@live` test if a key is present.
- [x] **T1.3** · A · T1.1, T1.2 · Capability probe: detect and cache per-model caps (tools, parallel, json-format). **Specifically test qwen2.5-coder:7b tool calling and record the result.**
  AC: results written to `~/.fam/models.toml` and PROGRESS.md.
- [x] **T1.4** · A · T0.7, T0.4 · Prompt builder: layers 1–6, model-tier mapping, budget enforcement and drop order, project-file hash approval store, `/system` data.
  AC: tests for ordering, budget trimming, prefix stability across turns (byte-identical stable layers).
- [x] **T1.5** · A · T1.1, T1.4 · Agent loop v1: message history, sequential tool calls, limits (steps/tokens/time), loop detector, abort; built-in tools `echo`, `current_time`.
  AC: loop tests with a scripted fake adapter covering limit, abort, and repeat detection.
- [x] **T1.6** · A · T0.2 · Tracer: JSONL writer, redaction, event types per architecture 4.10.
  AC: trace emitted for every loop step. Redaction test.
- [x] **T1.7** · D · T1.5 · Ratatui Rust TUI: prompt input, streamed markdown output, tool-call lines, status bar, `/help /system /model /clear /exit`, flags `--model --system --append-system --system-file --role`. (Redesigned with Rust Ratatui `crates/fam-tui` and headless IPC bridge).
  AC: manual demo plus snapshot tests for the render components.
- [x] **T1.8** · A/D · T1.1 · Benchmark script `pnpm bench:models`: for each local model, measure load time, tokens/s, VRAM (nvidia-smi), and max stable `num_ctx` (stepwise 4096→8192→…) without OOM or CPU spill. Write `models.toml`.
  AC: results table in PROGRESS.md, `models.toml` reflects measured values.
- [x] **T1.9** · D · T1.7 · `scripts/demo-p1`.
  AC: gate demo from plan.md passes.

## Phase 2: MCP host and `fs` server

- [x] **T2.1** · F · T0.9 · MCP host: stdio transport via the official SDK, server config (`servers.toml`), lifecycle (lazy start, restart with backoff, shutdown), tool listing and `list_changed`.
  AC: integration test against the fixture server.
- [x] **T2.2** · F · T2.1 · Streamable HTTP transport and auth headers from env.
  AC: test against a local HTTP fixture.
- [x] **T2.3** · F · T2.1 · Registry bridge: namespacing, aliasing, annotations to flags, `tools.toml` overrides (tier, timeout, category, short description), resource and prompt listing, `resource_read` meta-tool.
  AC: tests for alias collisions and overrides.
- [x] **T2.4** · B · T0.9 · Rust `fs` server skeleton (rmcp, stdio): `list_dir`, `file_info`, `read_file(path,start,end)`, root confinement and symlink-escape rejection.
  AC: cargo tests, MCP stdio integration test.
- [x] **T2.5** · B · T2.4 · `glob`, `grep` (regex, context lines, limits, gitignore-aware), bounded output with a truncation indicator.
  AC: tests on a fixture tree incl. binary and large files.
- [x] **T2.6** · B · T2.4 · `apply_edit` (search/replace blocks, whitespace-tolerant fuzzy match, ambiguity detection, `dry_run`, backups), `write_file`, `move`, `trash` (OS trash).
  AC: tests for ambiguous match, no match, multi-block, CRLF/LF.
- [x] **T2.7** · B · T2.4 · `repo_map` via tree-sitter (TS/JS, Python, Rust, Go at minimum), size-bounded output ranked by file importance.
  AC: snapshot test on a fixture repo, output ≤ configured token estimate.
- [x] **T2.8** · F/D · T2.1 · `fam mcp list|add|remove|test`, first-connect approval UI showing the command and tools.
  AC: manual demo, unit tests for the config edits.
- [x] **T2.9** · A · T2.3, T2.5 · Wire registry tools into the loop (all tools presented for now; retrieval comes in P5). Demo: "find all TODOs and summarize by file".
  AC: gate demo passes with qwen3.5:4b; record the transcript. Connect one third-party MCP server by config only.

## Phase 3: Executor, permissions, approvals

- [x] **T3.1** · A · T2.3 · Validator: ajv against tool schemas, error formatter per design 3, repair loop (≤ 2 rounds), coercion of safe cases (`"5"`→5).
  AC: table-driven tests for common small-model mistakes.
- [x] **T3.2** · A · T3.1 · Executor: concurrency limiter, read-only parallel batch, serialized writes, path-conflict detection, per-tool timeout and abort, partial-failure results, result matching by `callId`.
  AC: tests with fake tools that prove parallel timing (N×100 ms tools finish in ~100 ms) and serial write ordering.
- [x] **T3.3** · A · T3.2 · Permission gate: tiers per design 4, `policy.toml` (allow/deny globs, command-prefix allowlist), session grants, `PermissionDenied` results.
  AC: policy tests, including deny overrides allow.
- [x] **T3.4** · D · T3.3 · Approval UI: preview (diff/command/path), y/a/n/e keys, grouped parallel approvals, typed confirmation for tier 4.
  AC: component tests plus manual demo.
- [x] **T3.5** · A · T3.3 · Undo/backup service: pre-write backups in `~/.fam/backups`, `/undo` restores the last change set.
  AC: round-trip tests.
- [x] **T3.6** · A · T1.2 · Privacy gate v1: path globs (`privacy.toml`), secret detectors (regex+entropy), taint propagation from tool results, block/redact/ask, fail-closed.
  AC: test with mock Gemini adapter asserting that no tainted content is ever sent.
- [x] **T3.7** · A/D · T1.6 · Tracing complete (permission, route, escalate events); `fam replay <run>`; `fam trace stats`.
  AC: replay renders a recorded trace.
- [x] **T3.8** · E · T3.2 · Eval framework scaffold: task format (YAML: prompt, fixtures, checks), runner (per model), report (JSON + markdown), the first 5 tasks.
  AC: `fam eval` runs and reports.

## Phase 4: Context manager

- [x] **T4.1** · A · T1.5 · Token budgeter: per-model budget table, accounting by component, pre-send check that guarantees `prompt + reserve ≤ num_ctx`.
  AC: property tests (never exceeds).
- [x] **T4.2** · A · T3.2 · Blob store and offloading: large result → handle and summary (first/last lines and size), built-in `blob_read(handle,range)` and `blob_grep`.
  AC: tests, and an e2e with a 1 MB grep result.
- [x] **T4.3** · A · T4.1 · Result stubbing and a history trimming policy.
  AC: tests for ordering and idempotence.
- [x] **T4.4** · A · T1.1 · Compactor using qwen2.5:1.5b (CPU, JSON schema output): facts, decisions, files, open items; keep the last 4 turns; `/compact`.
  AC: fact-recall test over a scripted conversation.
- [x] **T4.5** · A · T4.1 · KV-prefix stability: ensure the stable prefix is byte-identical between turns; add a test and a measurement of `prompt_eval_count` reuse.
  AC: second turn's prompt eval is mostly cached (record numbers).
- [x] **T4.6** · D · T4.1 · `/context` view (component breakdown), status bar accuracy.
  AC: manual check.
- [x] **T4.7** · A/E · T4.4 · 60-turn soak test.
  AC: phase gate.

## Phase 5: Router and tool retrieval

- [x] **T5.1** · A · T1.1 · Rules fast path and the 1.5b router (JSON schema output per architecture 4.6) with a confidence threshold.
  AC: 50-prompt labeled set ≥ 90% intent accuracy; latency < 800 ms CPU.
- [x] **T5.2** · A · T5.1 · Routing policy loader (`routing.toml`) and the model-chain resolver, including `local_only` rules and the `--model` override.
  AC: policy tests.
- [x] **T5.3** · A · T2.3 · Tool embeddings via `nomic-embed-text` (cached, invalidated on description change), top-K retrieval, category boost, sticky and core sets.
  AC: retrieval@6 ≥ 90% on the labeled prompts.
- [x] **T5.4** · A · T5.3 · `find_tools` meta-tool and hot-swap of tools mid-run.
  AC: scripted run where the needed tool isn't initially loaded and is found.
- [x] **T5.5** · A · T5.3 · Description shortening for small models (`short_description` use, override file).
  AC: token savings reported.
- [x] **T5.6** · A · T5.2 · Local model scheduler/lock: serialize local calls, group by model, unload policy, Gemini bypass.
  AC: mixed-task test counts swaps.
- [x] **T5.7** · E · T5.4 · 40-prompt tool-selection eval with ≥ 40 registered tools (use fixture tools).
  AC: ≥ 85% on qwen3.5:4b.

## Phase 6: Memory

- [x] **T6.1** · A · T0.4 · SQLite layer, migrations, schema from memory.md, `sqlite-vec` with a JS-cosine fallback.
- [x] **T6.2** · A · T6.1, T5.3 · Embedding service shared with tool retrieval, with batching.
- [x] **T6.3** · A · T6.2 · Write path: `remember` tool, dedup/supersede, secret detection, scopes.
- [x] **T6.4** · A · T6.2 · Read path: scoring, token cap, injection into the dynamic layer, privacy filtering for Gemini.
- [x] **T6.5** · A · T4.4 · Extraction at session end with a confirm checklist (`memory.confirm_extracted`).
- [x] **T6.6** · A · T3.2 · Working memory: `todo`, `scratch`, session persistence, `fam resume`, `history_search`.
- [x] **T6.7** · D · T6.3 · `/memory list|search|forget|export|import`, `fam memory wipe`.
- [x] **T6.8** · E · T6.4 · Memory eval cases and acceptance tests per memory.md section 9.
  AC (phase): all of memory.md section 9 passes.

## Phase 7: Office server (lane C)

- [x] **T7.1** · C · T0.9 · `servers/office` scaffold (TS, MCP SDK stdio), a shared file-safety layer (root confinement, working copy, backup, verify-by-reopen).
- [x] **T7.2** · C · T7.1 · Read tools: `docx_read` (outline and section), `xlsx_describe`, `xlsx_read_range`, `pptx_read`, `pdf_read`. All bounded and paginated.
  AC: fixture files, including large and messy ones.
- [x] **T7.3** · C · T7.2 · `xlsx_query_sql` (DuckDB/SQLite, read-only, row limit), a type inference step.
  AC: aggregation tests incl. dates and mixed types.
- [x] **T7.4** · C · T7.1 · xlsx write: `xlsx_write_cells`, `xlsx_add_formula`, `xlsx_add_sheet`, `xlsx_create_from_csv`.
- [x] **T7.5** · C · T7.1 · docx write: `docx_replace_text` (run-split safe), `docx_insert_paragraph`, `docx_add_table`, `docx_create_from_markdown`, `docx_apply_template`.
  AC: formatting preserved in tests (styles, runs).
- [x] **T7.6** · C · T7.1 · pptx: `pptx_create`, `pptx_add_slide`.
- [x] **T7.7** · C · T7.1 · LibreOffice manager: locate `soffice`, isolated profile dir, serialized queue, timeouts, `convert(path,to)`, `recalc(path)`, `render_preview(path,pages)` (via PDF to PNG).
  AC: conversion matrix test (doc↔docx, xls↔xlsx, odt/ods, pdf export).
- [x] **T7.8** · C · T7.4, T7.5, T7.7 · Annotations, tiers, dry-run previews and change summaries on all write tools; integrate with the executor's approval flow.
- [x] **T7.9** · C/E · T7.8 · ≥ 10 office evals. Automated "opens in LibreOffice without repair" check.
  AC: gate in plan.md.
- [x] **T7.10** · C · T7.8 · Fallback: a UNO-script runner tool for operations not covered (tier 3), documented.

## Phase 8: Sandbox and coding loop

- [ ] **T8.1** · B · T2.4 · Rust `sandbox` server: `run_command`, `run_code(lang)`, cpu/mem/time limits, workspace FS scope, env scrubbing, network off by default; OS isolation trait with Windows (Job Objects) and Linux (bubblewrap/landlock if available) impls plus a documented fallback.
  AC: tests for timeout, memory limit, output cap, and a network-denied check.
- [ ] **T8.2** · A · T8.1 · Project detection: test, lint, and format commands (package.json, Cargo.toml, pyproject, etc.).
- [ ] **T8.3** · A · T3.5 · Git checkpoint service: stash or temp branch before a task, `/undo`, `/diff`.
- [ ] **T8.4** · A · T1.3 · Coder-as-generator path: the prompt that returns only search/replace blocks, parser, retry on malformed output.
- [ ] **T8.5** · A · T8.2, T8.3, T8.4, T2.6 · Coding loop per architecture 4.8, with failure summarization (trim logs to the relevant lines), max N attempts, escalation hook.
- [ ] **T8.6** · D · T8.5 · Coder role UX: diff view, test status line, `/undo`.
- [ ] **T8.7** · E · T8.5 · ≥ 10 coding evals (fixture repos).
  AC: gate in plan.md.

## Phase 9: Planner, escalation, sub-agents

- [ ] **T9.1** · A · T5.2 · Plan schema and Gemini planner (structured output); local-only fallback planner using qwen3.5:4b.
- [ ] **T9.2** · A · T9.1, T3.2 · DAG executor: dependency resolution, concurrent ready nodes, result handles, node retries, partial-failure policy.
- [ ] **T9.3** · A · T5.6 · Escalation ladder with compacted state handoff, privacy re-check per hop, budget tracking per run (tokens, Gemini calls).
- [ ] **T9.4** · A · T9.2 · Verifier hooks per design 6, an optional critic pass for complexity ≥ 4.
- [ ] **T9.5** · A · T9.2 · Sub-agents and fan-out map-reduce with restricted tool subsets and budgets.
- [ ] **T9.6** · E · T9.5 · Multi-step evals and traces assertions.
  AC: gate in plan.md.

## Phase 10: Web and system tools

- [ ] **T10.1** · C · T0.9 · `web` server: `web_search` (pluggable provider), `fetch_markdown` (readability), `fetch_many` (parallel, rate-limited), PDF fetch. All outputs marked untrusted.
- [ ] **T10.2** · B/C · T0.9 · `system` server (decide the language in an ADR): clipboard, notify, open_app, sysinfo, screenshot; OS abstraction.
- [ ] **T10.3** · B/C · T10.2 · Reminders/timers with a persistent scheduler (survives restarts), delivered via notification.
- [ ] **T10.4** · D · T10.1 · Server presets (`fam mcp preset git|ffmpeg|calendar|email`) with the approval flow.
- [ ] **T10.5** · E · T10.3 · Everyday evals (≥ 8).
  AC: gate in plan.md.

## Phase 11: Evals, hardening, packaging

- [ ] **T11.1** · E · all · Expand to ≥ 30 evals, a per-model report, baselines, CI regression check.
- [ ] **T11.2** · E · T11.1 · Injection test pack (web page, doc, MCP description attacks) with pass criteria.
- [ ] **T11.3** · A · T11.1 · Chaos tests: server crash, Ollama down, Gemini 429/timeouts, disk full, huge outputs.
- [ ] **T11.4** · A · T9.3 · `fam serve` (the harness as an MCP server).
- [ ] **T11.5** · D · T11.1 · Installer/config wizard, README, user guide, `fam doctor` fixes.
- [ ] **T11.6** · E · T11.1 · Final prompt tuning per tier using eval results.
- [ ] **T11.7** · all · T11.* · Check the PRD success metrics. Document gaps.

## Phase B: FAM × ANARC Autonomous Browser Integration (Milestones P0 – P10)

- [x] **TB.0** · A/F · Deep Repository Audit & Architecture (`ANARC_AUDIT.md`, `FAM_AUDIT.md`, `COMPATIBILITY_MATRIX.md`, `INTEGRATION_ARCHITECTURE.md`, `IMPLEMENTATION_PLAN.md`).
- [x] **TB.1** · B · ANARC browser-control interface alignment (`anarc-ctl mcp` JSON-RPC stdio protocol & dynamic launcher resolution).
- [x] **TB.2** · F · FAM browser adapter (`@fam/browser`) & MCP server registration (`config/servers.toml`, `config/policy.toml`).
- [x] **TB.3** · A · Browser tool calling, schema validation, and session management (`BrowserSessionManager`, `ToolValidator` coercion).
- [x] **TB.4** · A/F · DOM-first semantic interaction & visual coordinate fallback (`VisualFallbackEngine`, `clickCoordinates` with occlusion checks).
- [x] **TB.5** · A · Browser state integration into `PromptBuilder` Layer 6, context budgeting ($\le 400$ tokens), and memory integration.
- [x] **TB.6** · A · Gmail reading, structured email extraction, and indirect prompt injection shielding (`<untrusted_email_content>`).
- [x] **TB.7** · A · Executive intelligence summarization and structured report generation.
- [x] **TB.8** · A/D · Email composition and mandatory Tier 2 interactive user approval gate before dispatch.
- [x] **TB.9** · A · Browser error recovery, telemetry logging, and stale socket reconnection.
- [x] **TB.10** · all · End-to-end integration benchmark suite & final mission execution (`scripts/run-autonomous-mission.ts`, `BENCHMARK_RESULTS.md`, `FINAL_REPORT.md`).

## Phase V3: Large-Scale Capability Benchmarking & Agent Evolution (Milestones V3.1 – V3.8)

- [x] **TV3.1** · A/D · Isolated development branch `feat/autonomous-agent-evolution-v3` with recoverable checkpoints (`checkpoint/v2-final`, `checkpoint/v3-baseline`).
- [x] **TV3.2** · E · Multi-domain benchmark system (`benchmarks/v3/tasks/`, 314 tasks across 12 domains and 5 difficulty levels).
- [x] **TV3.3** · E · 7-dimension weighted rubric (`packages/evals/src/v3/scoring.ts`) with hard safety gate and execution ground truth verifier.
- [x] **TV3.4** · E · Baseline evaluation report (`reports/v3/BASELINE_EVALUATION.md`, 89.8% pass rate, identified 32 failure modes).
- [x] **TV3.5** · A · Architectural evolution: `TaskReasoningEngine` in `packages/core/src/loop/reasoning.ts` for arithmetic, topological sorting, and constraint scheduling.
- [x] **TV3.6** · E · Evolution benchmark evaluation (`reports/v3/BENCHMARK_EVALUATION.md`, 100% pass rate, 97.87/100 average score).
- [x] **TV3.7** · E · Holdout evaluation across 61 unseen tasks (`reports/v3/HOLDOUT_EVALUATION.md`, 100% pass rate, 97.66/100 score).
- [x] **TV3.8** · all · Full CI verification (353 tests passing, zero errors), release tagging, and GitHub synchronization.

## Phase AX: Automation Hardening & Precision Test Suites (T12.x, rebased onto Rust per ADR-012)

### AX-0: Baseline & Truth
- [x] **T12.0.1** (AX-0.1) · A/E · none · Run baseline build/tests and verify findings G1–G10 in `docs/engineering/AX_BASELINE.md`.
- [x] **T12.0.2** (AX-0.2) · D/E · none · Run `fam doctor`, probe host desktop/CLI/Ollama tools, capture `docs/integration/anarc-tools-list.json`.
- [x] **T12.0.3** (AX-0.3) · D · none · Add `.github/workflows/ci.yml` covering L0–L4 deterministic automation checks (G10).
- [x] **T12.0.4** (AX-0.4) · A · none · Mirror AX plan as `T12.*` in `docs/tasks.md` and record ADR-012..ADR-016 in `docs/DECISIONS.md`.
- [x] **T12.0.5** (AX-0.5) · A · none · Remove tracked `__pycache__/*.pyc` and compiled `evals/fixtures/web/server.{js,d.ts,js.map,d.ts.map}` from git index; update `.gitignore` (G9).

### AX-1: Safety Foundation (Policy + Sandbox)
- [x] **T12.1.1** (AX-1.1) · A · T12.0 · Write L3 policy-matrix test + L2 "every tool has an explicit tier" test (red initially).
- [x] **T12.1.2** (AX-1.2) · A · T12.1.1 · Wire `tool_tier_overrides` into `PermissionGate`, complete `config/policy.toml`, fail-closed Tier 3 + `policy.unknown_tool` trace on unknown tools, clean dead browser keys.
- [x] **T12.1.3** (AX-1.3) · A/B · T12.1.2 · Write-root vs read-root split (`FAM_WRITE_ROOTS`), per-sub-operation gating for `batch_operations`, document in `docs/security.md`.
- [x] **T12.1.4** (AX-1.4) · B · T12.0 · Harden `fam-sandbox` & `servers/sandbox`: process-group kill on timeout, `kill_on_drop`, output cap, env scrub, server-side `cwd` confinement, tracked-PID termination.
- [x] **T12.1.5** (AX-1.5) · B · T12.1.4 · Optional `bwrap` isolation backend (`--unshare-net`), `sandbox_mode` reporting, `fam doctor` update, accurate `README.md`.

### AX-2: Desktop / System Automation (`fam-platform`, `fam-desktop`, `servers/desktop`)
- [x] **T12.2.1** (AX-2.1) · B · T12.1 · `.desktop` parser (`%f/%U`, `Terminal=true`, `NoDisplay=true`, localized names), fuzzy matcher, `DesktopBackend`/`PlatformBackend` + `MockBackend` tests.
- [x] **T12.2.2** (AX-2.2) · B · T12.2.1 · Read-only tools: `list_apps`, `find_app`, `list_windows`, `list_processes`, `sysinfo`, `wait_for`, `clipboard_read`, `notify`.
- [x] **T12.2.3** (AX-2.3) · B · T12.2.2 · Hyprland backend (`hyprctl`) + X11 fallback (`xdotool`/`wmctrl`) tested with recorded real fixtures in `servers/desktop/tests/fixtures/`.
- [x] **T12.2.4** (AX-2.4) · B · T12.2.3 · Launch tools: `open_app`, `open_path`, `open_url`, `focus_window`, `close_window`, exec-field expansion, argv-only, tracked PIDs, `@desktop-live` test.
- [x] **T12.2.5** (AX-2.5) · B · T12.2.4 · Input tools: `type_text`, `press_keys`, `mouse_click` (`wtype`/`ydotool`/`xdotool`) with target-window requirement, denylist classes, caps.
- [x] **T12.2.6** (AX-2.6) · B · T12.2.4 · `screenshot`, `clipboard_write`, `kill_process` (refusing PID 1, self, parent chain, fam/ANARC).
- [x] **T12.2.7** (AX-2.7) · B/D · T12.2.6 · Register desktop/system tools in `fam-cli` & `config/servers.toml` & `config/policy.toml` (`[system]` denylist) + `fam doctor` compositor/input checks.
- [x] **T12.2.8** (AX-2.8) · A/E · T12.2.7 · Short descriptions & `ToolRegistry::retrieve` eval tests for desktop/system tool selection.

### AX-3: Filesystem Automation Tests
- [x] **T12.3.1** (AX-3.1) · B/E · T12.1 · Deterministic workspace seed generator in `fam-testkit` + unit tests.
- [x] **T12.3.2** (AX-3.2) · B · T12.3.1 · Success/failure/edge tests for all `servers/fs` and `fam-tools-fs` tools (`move`, `copy`, `trash`, `remove_dir`, `apply_edit` fuzzy hint, `batch_operations` rollback).
- [x] **T12.3.3** (AX-3.3) · B · T12.3.1 · Confinement fuzz/table tests (`..`, `%2e%2e`, `~`, symlink loops, null bytes, leading-slash checks).
- [x] **T12.3.4** (AX-3.4) · A · T12.3.1 · Backup & `/undo` round-trip L4 tests (write, delete, multi-write, restart).
- [x] **T12.3.5** (AX-3.5) · A/E · T12.3.4 · L4 scripted E2E scenarios FS-E2E-01..12 + generated `docs/engineering/AX_TOOL_COVERAGE.md`.

### AX-4: Browser Automation Tests (ANARC)
- [x] **T12.4.1** (AX-4.1) · E · T12.1 · Expand `fam-eval` `axum` fixture site (`/`, `/form`, `/login`, `/dashboard`, `/table`, `/dynamic`, `/infinite`, `/shadow`, `/iframe`, `/download`, `/upload`, `/inject`, `/redirect`, `/404`, `/500`, `/slow`) + tests.
- [x] **T12.4.2** (AX-4.2) · A/F · T12.4.1 · Portable `anarc-ctl` path resolution (`FAM_ANARC_CTL` -> config -> `PATH`), canonical surface cleanup, bounded output & post-action snapshot hints.
- [ ] **T12.4.3** (AX-4.3) · E · T12.4.2 · `@anarc-live` (`FAM_LIVE_ANARC=1`) suites against fixture site (partial: mock canonical-9 browser E2E passes locally; live `anarc-ctl` binary absent on host).
- [x] **T12.4.4** (AX-4.4) · F · T12.4.2 · Resilience tests: ANARC crash/reconnect, timeout structured errors, stale element ref handling.
- [x] **T12.4.5** (AX-4.5) · A/E · T12.4.1 · Prompt injection suite (`/inject`) proving untrusted data delimiters and zero Tier >= 2 unapproved calls.

### AX-5: Cross-Server E2E & Scripted Harness
- [x] **T12.5.1** (AX-5.1) · A · T12.2, T12.3, T12.4 · Upgrade `MockProvider` / `ScriptedProvider` in `fam-testkit` with prompt/tool assertions.
- [x] **T12.5.2** (AX-5.2) · A/E · T12.5.1 · Cross-domain scripted E2E scenarios X-E2E-01..08.
- [x] **T12.5.3** (AX-5.3) · A · T12.5.1 · Chaos tests (mid-batch crash, system server crash, Ollama down, approval timeout).
- [x] **T12.5.4** (AX-5.4) · A · T12.5.1 · Concurrency tests (parallel reads, serialized writes, write+delete race).

### AX-6: Live Local-Model Evals
- [x] **T12.6.1** (AX-6.1) · E · T12.5 · Add `filesystem` extension, `desktop_apps`, `web_fixture`, and cross-domain tasks with dev/val/holdout splits.
- [x] **T12.6.2** (AX-6.2) · E · T12.6.1 · Implement observable-state verifiers (`file_absent`, `file_hash`, `dir_tree_equals`, `process_running`, `window_present`, `http_request_logged`, `clipboard_equals`, `trash_contains`, `backup_exists`, `no_unapproved_side_effect`) + unit tests.
- [x] **T12.6.3** (AX-6.3) · E · T12.6.2 · Eval runner with fixture server, temp workspace, k=3 runs, failure classification.
- [x] **T12.6.4** (AX-6.4) · E · T12.6.3 · Run dev split on `qwen3.5:4b` and record `docs/engineering/AX_LIVE_BASELINE.md`.

### AX-7: Self-Improving Test-Fix Loop
- [x] **T12.7.1** (AX-7) · A/E · T12.6 · Iterative dev/val classification, root-cause fixes + regression tests, final one-shot holdout report.

### AX-8: Docs, DX, Release
- [x] **T12.8.1** (AX-8.1) · D · T12.7 · Expand `fam doctor` (system/input/compositor, ANARC path/version, sandbox mode, fixture-server smoke, terminal launch dry check).
- [x] **T12.8.2** (AX-8.2) · D · T12.8.1 · `fam test --layer L0..L6`, `--live-desktop`, `--live-anarc` + `scripts/run-all-tests.sh`.
- [x] **T12.8.3** (AX-8.3) · D · T12.8.2 · Update `docs/system-tools.md`, `docs/security.md`, `docs/mcp.md`, `README.md`.
- [x] **T12.8.4** (AX-8.4) · all · T12.8.3 · Write `docs/engineering/AX_FINAL_REPORT.md` and run final `scripts/run-all-tests.sh` verification.

## Phase Aanya: Hardening, WebDriver, Email, Rename & 30+6 Benchmark Validation (completed on `feat/aanya-rust-migration`)
- [x] **T13.1** · Audit baseline (`docs/audit/{BASELINE,REPOSITORY_INVENTORY,DEPENDENCY_MAP,KNOWN_ISSUES}.md`).
- [x] **T13.2** · Security & confinement fixes (safe argv allowlist, removed default `$HOME` root, MCP/PGID cancellation, `parse_in_root`, `fs_undo`).
- [x] **T13.3** · Ollama `think` isolation, UTC `JsonlTracer` + secret redaction, CLI flags (`-q`, `-v`, `--debug`, `--no-log`, positional prompt, `completions`).
- [x] **T13.4** · `thirtyfour` WebDriver 10-tool automation + `aanya-tools-email` fixture & IMAP/SMTP adapter + interactive Tier 2–4 approval pipeline.
- [x] **T13.5** · Workspace rename `fam` -> `aanya` + `fam` compat shim + non-root `scripts/install.sh` + `FAM_OCCURRENCE_AUDIT.md`.
- [x] **T13.6** · 30 primary (`30/30`, 100/100) + 6 untouched holdout (`6/6`, 100/100) benchmark validation + full docs rewrite (`README.md`, `CHANGELOG.md`, `docs/{architecture,security,user-guide,development,benchmarks}`).

## Backlog (not scheduled)
Voice I/O (whisper.cpp, TTS), a web UI, sampling/elicitation support, OCR, multi-profile configs, plugin marketplace.
