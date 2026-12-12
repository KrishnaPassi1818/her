# Orchestration & Agent Loop

Implemented in `crates/aanya-agent/src/{lib,state,stuck,fix_loop,hooks}.rs`.

## Explicit State Machine

`AgentStateMachine` enforces valid transitions across:
`Idle -> Thinking -> ToolCall -> AwaitingApproval -> ToolExec -> Verify -> Done | Failed`.

## Tool Selection (`select_tools_for_turn`)

Because small local models (`qwen3.5:4b`) degrade when flooded with 50+ schemas, `select_tools_for_turn` inspects the user query for domain signals (`http://`/`browser`/`guitar` -> `WEB_ALIASES`, `email`/`inbox`/`mailbox`/`draft` -> `EMAIL_ALIASES`, `calculator`/`window`/`desktop`/`app` -> `DESKTOP_ALIASES`, default -> `CORE_ALIASES`) and calls `ToolRegistry::retrieve(query, active, cap)` (capped at `16`–`20` tools).

## Failure Handling, Retries & Loop Guards

- **Qwen Thinking Isolation:** For `qwen*` models, `ChatRequest.think` sets `Some(false)` so Ollama neither hides answers inside `message.thinking` nor triggers Qwen's streaming XML tool-call bug; `OllamaRespMessage.thinking` is also isolated from `ChatChunk.delta`.
- **Malformed Model Output Recovery:** If `collect_stream_response` hits an Ollama XML/JSON parse error (`retried_parse`), `AgentLoop` appends one structured correction message and retries safely instead of aborting.
- **Empty Final Response Guard:** If tool execution finished cleanly and the assistant emits an empty message (`full_text.trim().is_empty()`), `AgentLoop` nudges once (`nudged_empty`) for a concrete verified summary.
- **Stuck & Oscillation Detection (`StuckDetector`):** Tracks identical consecutive tool call signatures (`repetition_threshold`, default `3`) and sustained 2-step oscillations (`A -> B -> A -> B -> A -> B`, allowing one legitimate `navigate -> stale error -> navigate -> retry` recovery cycle!). On first trigger, a non-fatal warning (`loop_warnings < 3`) redirects the model to switch tools rather than immediately aborting; sustained loops terminate with `ErrorCode::LoopDetected`.
- **Checkpoints & Rollback:** Before mutating FS tools execute, `AgentLoop::snapshot_before_write` snapshots target files via `CheckpointManager` (`~/.aanya` or temp benchmark dir). Users or agents can rewind via `/undo`, `/rewind`, or `fs_undo`.
