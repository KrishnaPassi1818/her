# Tool Contracts

All in-process tools implement `aanya_tools::Tool` (`crates/aanya-tools/src/lib.rs`) and follow one shared validation, policy, timeout, and cancellation pipeline.

## `ToolSpec` Structure

Every tool publishes a static `aanya_types::ToolSpec`:
- `name`: canonical dotted identifier (`fs.read_file`, `browser.navigate`, `email.send`)
- `alias`: model-facing function identifier (`fs_read_file`, `browser_navigate`, `email_send`)
- `input_schema`: strict JSON Schema validated with `jsonschema::validate` prior to execution
- `annotations`: `read_only_hint`, `destructive_hint`, `idempotent_hint`, `open_world_hint`
- `tier`: `Tier::ReadOnly (0)`, `WorkspaceWrite (1)`, `PromptWrite (2)`, `ShellControl (3)`, `DestructiveAdmin (4)`
- `timeout_ms`: bounded execution timeout enforced by `tokio::time::timeout` + task abort
- `tainted_output`: marks untrusted external data (`browser.*`, `web.*`, `email.list/get/summarize`)

## Execution Pipeline

`execute_tool_call_with_approval` executes steps in order:

1. **Name repair (`repair_tool_name`)**: exact alias match, dot-to-underscore normalization, or bounded Levenshtein `<= 3` lookup against registered aliases.
2. **Argument repair (`repair_arguments`)**: schema-driven common path-key remapping (`source`/`src`/`path` -> `from`, `destination`/`target` -> `to`, `file_path` -> `path`), unwrapping double-encoded JSON objects/arrays, and coercing stringified numbers/booleans.
3. **JSON Schema validation**: rejects missing required properties or invalid types with `ToolError::Validation` (surfaced to the model for self-correction).
4. **Permission check (`PermissionGate`)**: evaluates global pause kill-switch, explicit `deny` globs, Plan mode, Tier 4 refusal/confirmation, allowlist globs, Tier 3 safe-argv allowlist, and write-root boundary checks.
5. **Interactive approval (optional)**: when `decision.requires_prompt` and `interactive_approval == true`, emits `AgentEvent::ApprovalRequest` and awaits `SessionCommand::ApprovalDecision` (bounded at 60s or cancellation). Hard safety blocks (`requires_prompt == false`) never prompt.
6. **Panic & timeout isolation**: runs `tool.call(ctx, args)` inside a spawned Tokio task selected against `cancel.cancelled()` and `timeout_ms`; panics or aborts convert into structured error `ToolResult` entries rather than crashing `aanya`.

## Typed Errors & Cancellation

- `ToolError`: `Validation`, `PermissionDenied`, `Execution`, `Timeout(u64)`, `Cancelled`.
- `ToolCtx.cancel` propagates Ctrl+C / `SessionCommand::Interrupt` directly into subprocess execution (`aanya-sandbox` PGID `SIGTERM -> SIGKILL`), WebDriver operations (`aanya-browser`), and MCP requests (`notifications/cancelled` in `aanya-mcp`).
