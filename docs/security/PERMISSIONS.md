# Permissions & Risk Tiers

Policy enforcement is implemented in `crates/aanya-policy/src/lib.rs` and configured in `config/policy.toml`.

## Five-Tier Risk Model

| Tier | Name | `default` Approval Mode Behaviour | Examples |
|---:|---|---|---|
| `0` | `ReadOnly` | Auto-approved | `fs.read_file`, `search.grep`, `email.list`, `email.summarize`, `browser.extract`, `browser.detect`, `code.test_run`, `web.http_request` |
| `1` | `WorkspaceWrite` | Auto-approved (confined inside `write_roots`) | `fs.write_file`, `fs.edit_file`, `fs.move_file`, `fs.create_directory`, `fs.undo`, `email.create_draft`, `browser.launch`, `browser.navigate`, `browser.click`, `browser.type`, `browser.screenshot` |
| `2` | `PromptWrite` | Requires prompt/approval (`requires_prompt = true`) | `fs.trash`, `browser.download`, `browser_upload`, `desktop.app_open`, `desktop.open_url`, `desktop.open_path`, `desktop.close_window` |
| `3` | `ShellControl` | Requires approval unless `shell.run_command` matches `commandPrefixAllowlist` safely | `shell.run_command`, `email.send`, `desktop.kill_process`, `desktop.type_text`, `sandbox.run_*`, any unknown tool (fail-closed!) |
| `4` | `DestructiveAdmin` | **Never** auto-approved (`requires_prompt = true`, explicit confirmation always needed) | `fs.delete_file`, `fs.delete`, `admin.*` |

## Approval Modes (`--approval-mode`)

- `default`: T0–T1 auto-approved inside `write_roots`; T2–T4 prompt for explicit approval (or deny immediately if non-interactive).
- `accept-edits`: same as `default`, emphasizing workspace edits without prompting T2+ shell/admin operations.
- `plan`: blocks all mutating tools (`tier >= WorkspaceWrite`).
- `bypass-safe`: auto-approves T0–T3 (`Tier <= ShellControl`) inside confined paths while still rejecting T4 (`DestructiveAdmin`), explicit `deny` rules, and global panic lock.

## Interactive Approval & Global Kill Switch

- When `AgentConfig.interactive_approval` is `true` and a check returns `requires_prompt: true` (and is NOT blocked by `deny` or path escapes), `AgentLoop` transitions to `AwaitingApproval`, emits `AgentEvent::ApprovalRequest`, and waits for `SessionCommand::ApprovalDecision` (`approve`, `approve_once`, `approve_session`, or `deny`).
- Running `aanya panic` writes the lock file checked by `PermissionGate::set_pause_all`; clearing via `aanya panic --resume` restores normal policy evaluation.
- Strict fail-closed resolution (`strict_unknown_tools = true`): any unrecognized tool defaults to Tier 3 (`ShellControl`) and logs `policy.unknown_tool`. Every registered tool's tier coverage is tested automatically by `policy_coverage.rs`.
