# Security & Permission Architecture

FAM enforces a zero-trust execution boundary across all model interactions, filesystem operations, and tool invocations.

---

## 1. Safety Tiers & Permission Gates

Every native tool and MCP server tool is mapped to an explicit permission tier in `config/policy.toml` (`[policy.toolTierOverrides]`):

| Tier | Enum (`fam_types::Tier`) | Policy | Examples |
|---|---|---|---|
| **Tier 0** | `ReadOnly` | Auto-approved | `fs.read_file`, `fs.list_dir`, `search.grep`, `desktop.windows_list`, `browser_see` |
| **Tier 1** | `WorkspaceWrite` | Auto-approved inside write roots (with backup/undo) | `fs.write_file`, `fs.edit_file`, `fs.move_file`, `git.exec`, `browser_do` |
| **Tier 2** | `PromptWrite` | Requires user approval (or `BypassSafe`) | `fs.trash`, `desktop.app_open`, `desktop.open_url`, `browser_upload`, out-of-write-root Tier 1 writes |
| **Tier 3** | `ShellControl` | Requires user approval (prefix allowlist or `BypassSafe`); **fail-closed default for unknown tools** | `shell.run_command`, `sandbox.run_*`, `sandbox.terminate_process` |
| **Tier 4** | `DestructiveAdmin` | Never auto-approved (even in `BypassSafe`); requires explicit confirmation | `fs.delete`, `fs.delete_file`, `admin_*` |

### Fail-Closed Unknown Tool Policy
- `PermissionGate` (`crates/fam-policy`) resolves every tool against `config/policy.toml` (`toolTierOverrides`).
- Any tool missing an explicit policy tier fails closed to **Tier 3 (`ShellControl`)** and emits a `policy.unknown_tool` trace warning.
- `fam-cli` MCP bridging (`crates/fam-cli/src/mcp_bridge.rs`) likewise fails closed to Tier 3 for unlisted external MCP tools.

### Per-Sub-Operation Batch Gating
- `batch_operations` does not rely solely on the wrapper tool tier: `PermissionGate::check_tool_with_context` evaluates every sub-operation (`write`, `move`, `copy`, `trash`, `delete`, etc.) and its target path individually. If any sub-operation is denied (for example, `delete` at Tier 4) or targets a path outside write roots, the entire batch is gated/denied accordingly.

---

## 2. Approval Modes & Kill Switch

- **`--approval-mode default`**: Tier 0 and Tier 1 (within write roots) auto-approve; Tier 2 and Tier 3 require approval; Tier 4 requires explicit typed confirmation.
- **`--approval-mode accept-edits`**: Same as default for edits; Tier 2/3 still prompt.
- **`--approval-mode plan`**: Blocks all mutating tools (`tier >= Tier::WorkspaceWrite`).
- **`--approval-mode bypass-safe`**: Auto-approves Tier 2 and Tier 3; **never** auto-approves Tier 4 / `admin_*` or explicit `deny` rules.
- **Global Kill Switch (`fam panic` / `~/.fam/panic.lock`)**: Immediately blocks **all** tools including Tier 0 until `fam panic --resume`.

---

## 3. Read Roots vs. Write Roots

- **In-process native tools (`fam-tools-fs`)**: Confined by `cap-std` (`WorkspaceRoot` + `SafePath`) strictly to the workspace directory. Symlink escapes fail at the kernel/VFS boundary.
- **MCP `fam-fs` server (`servers/fs/src/confinement.rs`)**:
  - **Read roots**: Workspace root, `$HOME` (and `Downloads`, `Documents`, `Desktop` if present), plus colon-separated paths in `FAM_AUTHORIZED_ROOTS`.
  - **Write roots**: Workspace root plus explicit colon-separated paths in `FAM_WRITE_ROOTS` (never auto-authorizing all of `$HOME` for writes/deletes).
  - **Tier Escalation**: In `PermissionGate`, write operations targeting paths outside `write_roots` escalate by one tier (e.g., Tier 1 → Tier 2). In `fam-fs`, writes outside `write_roots` are rejected server-side (`AccessDenied`).
- **Path traversal & normalization**: Rejects `..` escapes and symlink escapes; handles leading-slash normalization only for explicit `home/`/`root/` prefixes while keeping `etc/passwd` relative to workspace.

---

## 4. Privacy Gate & Secret Scrubbing

- `PrivacyGate` (`crates/fam-policy/src/privacy.rs`) blocks local-only path globs (`**/.env*`, `**/secrets/**`, `**/*.pem`, `**/*.key`) and detects API tokens (`AIza...`, `sk-...`, `ghp_...`) before any outbound cloud call, failing closed on error.
- `JsonlTracer` (`crates/fam-trace`) redacts secret patterns before writing JSONL traces.
- `fam-sandbox` scrubs environment variables (`env_clear()`), retaining only an explicit safe allowlist (`PATH`, `LANG`, `TERM`, `HOME`, `CARGO_HOME`, `RUSTUP_HOME`) so `*_KEY`, `*_TOKEN`, `*SECRET*`, `GEMINI_*`, and `MISTRAL_*` never leak to child processes.
