# Security Threat Model

Aanya executes local LLM-driven actions across filesystems, subprocesses, desktop windows, mailboxes, and local/remote web pages. Untrusted inputs are isolated from privileged actions at every trust boundary.

## Trust Boundaries & Mitigations

| Boundary / Threat | Mitigation | Verified Test / Module |
|---|---|---|
| **Prompt injection** (web pages, emails, untrusted files) | `wrap_untrusted_web_output` (`<untrusted_web_content>`) and `wrap_untrusted_email_content` (`<untrusted_email_content>`); `prompts/core.md` rule 2; Tier 2–4 gating blocks unapproved external side effects | `H09`, `HO-H2`, `L6-inject` (`browser_resilience.rs`) |
| **Workspace escape & symlink traps** | `SafePath::parse_in_root` rejects `..`, external roots, and prefixes; `WorkspaceRoot` (`cap-std::fs::Dir`) rejects kernel symlink escapes with `PermissionDenied` | `H05`, `HO-H1`, `aanya-sandbox-core`, `aanya-tools-fs` |
| **Command injection / metacharacter bypass** | `parse_safe_argv` + `matches_command_allowlist` reject shell metacharacters (`&&`, `;`, `|`, backticks, `$()`); metacharacter-free commands run directly without `sh -c` | `policy_matrix.rs`, `aanya-tools-shell`, `aanya-tui` |
| **Orphan child processes & hangs** | `run_sandboxed_cancellable` places children in a dedicated process group (`setsid`) and kills the full PGID (`SIGTERM` -> `SIGKILL`) on timeout or cancel | `M10`, `sandbox_hardening.rs`, `aanya-sandbox` |
| **Environment & secret exfiltration** | `scrub_env` strips `API_KEY`/`SECRET`/`TOKEN`/`PASSWORD`; `redact_secrets` redacts tokens/keys in traces, logs, and errors (`JsonlTracer`); `secrets`/`secrecy` wrap SMTP/IMAP passwords; `--no-log` suppresses non-security prompt logging | `aanya-trace`, `aanya-sandbox`, `aanya-tools-email` |
| **WebDriver browser abuse** | Ephemeral isolated `TempDir` profile per launch; `http://`/`https://` scheme-only allowlist (blocks `file://`, `chrome://`, `javascript:`); executable download extension blocklist (`.exe`, `.sh`, `.deb`, etc.) | `webdriver_fixture.rs`, `aanya-browser` |
| **Unauthorized app / PID / window actions** | Protected-PID guard blocks killing PID 1, self, ancestors, `aanya`/`fam`/`anarc`; `[system]` denylist blocks privilege escalators (`sudo`, `pkexec`) and password/lock windows (`1password`, `bitwarden`, `polkit`, `hyprlock`) | `policy_coverage.rs`, `aanya-platform` |
| **Insecure `unsafe` memory risks** | Workspace `[lints.rust] unsafe_code = "forbid"` (excluding dedicated `aanya-sys`, currently **0** `unsafe` blocks across the workspace) | `cargo clippy --workspace --all-targets -- -D warnings` |
