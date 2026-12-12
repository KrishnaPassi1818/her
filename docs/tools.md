# `fam` Tool Reference

All tools are namespaced `server.tool` (aliased to `server_tool` for local Qwen models), schema-validated via AJV/Zod with automatic argument repair (`ToolValidator`), and capped at `8,000` characters inline (overflow offloaded to blobs).

## Servers & Capabilities

| Server | Transport | Key Tools | Notes |
|---|---|---|---|
| `fam-fs` (`servers/fs`) | stdio (Rust) | `read_file`, `write_file`, `apply_edit`, `list_dir`, `file_info`, `glob`, `grep`, `move`, `trash`, `delete`, `repo_map`, `find_symbol` | Root-confined; symlink escape rejected |
| `fam-sandbox` (`servers/sandbox`) | stdio (Rust) | `run_command`, `run_script`, `run_python`, `run_node`, `process_status` | Workspace-scoped sandbox with timeouts |
| `@fam/code` (`servers/code`) | stdio (TS) | `diagnostics`, `definition`, `references`, `symbols`, `format`, `lint`, `typecheck`, `build`, `test_run`, `test_coverage_report` | Structured `file:line:msg` & test digests |
| `@fam/git` (`servers/git`) | stdio (TS) | `status`, `diff`, `log`, `show`, `blame`, `add`, `commit`, `branch`, `switch`, `stash`, `restore`, `tag`, `merge`, `rebase`, `worktree`, `bisect` | Remote ops (`push`/`fetch`/`pull`) disabled (D5) |
| `@fam/web` (`servers/web`) | stdio (TS) | `web_search`, `fetch_markdown`, `http_request` | `http_request` allows localhost by default |
| `@fam/office` (`servers/office`) | stdio (TS) | `docx_*`, `xlsx_*`, `pptx_*`, `pdf_read`, `xlsx_query_sql`, LibreOffice `convert`/`recalc` | Isolated soffice profile + verify-by-reopen |
| `@fam/browser` (`packages/browser`) | stdio / CDP | ANARC MCP tools, `connectCdpTargets` (`browser.connect`), `runA11yAudit` | Untrusted content wrapped; DOM-first |
| `fam-desktop` (`servers/desktop`) | stdio (Rust) | `apps_list`, `apps_search`, `app_open`, `open_url`, `windows_list`, `system_info` | Allowlisted argv-only launch; G4 focus guard |
