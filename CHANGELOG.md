# Changelog

All notable changes in **HER** (`her`), including its prior **Aanya** (`aanya`) and legacy `fam` milestones.

## [0.1.0-her] - 2026-12-12

### Changed
- Renamed project identity across the entire repository from **Aanya** (`aanya`) to **HER** (`her`), updating GitHub repository metadata to `https://github.com/KrishnaPassi1818/her`.
- Renamed all 31 crates (`her-*`), workspace servers (`her-fs`, `her-sandbox`, `her-desktop`), schemas (`schemas/her-error.schema.json`), benchmark suite (`benchmarks/her/tasks`, `--suite her`), immutable guard directory (`.her/immutable.txt`), and TUI prompt (`her > `).
- Renamed canonical binaries to `her` and `her-tui`, replacing the transitional `fam` shim with an optional `aanya` forwarding compatibility shim (`crates/her-cli/src/aanya_shim.rs`).
- Added idempotent, non-destructive, validated migration (`her migrate` and startup auto-migration) across `~/.aanya`/`~/.fam` -> `~/.her` and XDG directories (`~/.config/aanya`, `~/.local/share/aanya`, `~/.cache/aanya` -> `her`), plus `HER_*` env vars with `AANYA_*`/`FAM_*` fallback.
- Wired `tui-backend` NDJSON IPC, per-turn cancellation tokens, and extended approval decision aliases in `her-agent`, `her-cli`, and `her-tui`.

## [0.1.0-aanya] - 2026-12-12

### Added
- Renamed workspace crates (`aanya-*`), schemas (`schemas/aanya-error.schema.json`), config dir (`~/.aanya` with non-destructive `~/.fam` migration backup), env vars (`AANYA_*` with `FAM_*` fallback), and canonical `aanya` CLI binary alongside a transitional `fam` compatibility shim.
- Shell completions (`aanya completions bash|zsh|fish`) and verified non-root installer (`scripts/install.sh`).
- Native `thirtyfour` WebDriver automation (`browser.detect`, `browser.launch`, `browser.tabs`, `browser.navigate`, `browser.search`, `browser.click`, `browser.type`, `browser.extract`, `browser.screenshot`, `browser.download`) with ephemeral `chromedriver`, isolated `TempDir` profiles, HTTP/HTTPS URL confinement, and executable download blocking.
- Email workflow crate `aanya-tools-email` (`email.list`, `email.get`, `email.summarize`, `email.create_draft`, Tier-3 approval-gated `email.send`) with deterministic `FixtureMailboxBackend` and async TCP/`rustls` IMAP/SMTP client.
- Interactive Tier 2–4 approval pipeline (`execute_tool_call_with_approval`, `AgentEvent::ApprovalRequest`, `SessionCommand::ApprovalDecision`) inside `aanya-tools` and `aanya-agent`.
- `fs.create_directory` (`CreateDirTool`) and `fs.undo` (`FsUndoTool`) backed by shared `CheckpointManager`.
- Verbose CLI UX flags (`[PROMPT]`, `-q/--quiet`, `-v/--verbose`, `--debug`, `--no-log`, `tools list [--json]`) and real UTC ISO-8601 secret-redacted `JsonlTracer`.
- 30-task Primary (`E01`–`E10`, `M01`–`M10`, `H01`–`H10`) + 6 untouched Holdout (`HO-E1`–`HO-H2`) benchmark suite (`aanya bench run --suite aanya`) covering 14 injected fault/recovery scenarios and 100-point 6-dimension scoring.

### Security & Reliability Fixes
- Replaced naive string `.starts_with()` shell allowlist matching with `parse_safe_argv` + `matches_command_allowlist` rejecting shell metacharacters (`&&`, `;`, `|`, backticks, `$()`).
- Removed automatic inclusion of `$HOME`, `Downloads`, `Documents`, and `Desktop` in `Confinement::with_authorized_roots` (`servers/fs`).
- Replaced `sh -c` process spawns in `aanya-tools-shell` (for metacharacter-free argv) and `aanya-tui` (`--backend-bin` + `--backend-arg`).
- Added cancellation token propagation + MCP `notifications/cancelled` (`aanya-mcp`) and PGID `SIGTERM -> SIGKILL` cancellation (`aanya-sandbox`).
- Removed all `unsafe` blocks across the workspace (including replacing `libc::kill` in `servers/sandbox`).
- Preserved `WorkspaceRoot` confinement for workspace-internal absolute paths (`SafePath::parse_in_root`), fixed `code_test_run` diff line digests and `"test"` arg deduplication, reported `git_exec` exit codes, prevented Qwen thinking-field leaks and XML parser hangs, and guarded `fs_edit_file` against identical `old_text == new_text` no-op edits.
