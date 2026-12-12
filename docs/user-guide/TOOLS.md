# Built-in Tool Catalogue

Verified live via `aanya tools list` (canonical name, alias, and default `config/policy.toml` risk tier):

## Filesystem (`aanya-tools-fs`, `servers/fs`)
- **T0 (`ReadOnly`):** `fs.read_file`, `fs.read_file_range`, `fs.read_multiple`, `fs.read_binary`, `fs.list_dir`, `fs.tree`, `fs.file_info`, `fs.get_file_metadata`, `fs.exists`, `fs.compare_files`, `fs.file_hash`, `fs.glob`, `fs.grep`, `fs.search_files`, `fs.repo_map`, `fs.find_symbol`
- **T1 (`WorkspaceWrite`):** `fs.write_file`, `fs.create_file`, `fs.append_file`, `fs.edit_file`, `fs.apply_edit`, `fs.apply_patch`, `fs.replace_file`, `fs.create_directory`, `fs.write_binary`, `fs.copy`, `fs.move`, `fs.move_file`, `fs.rename`, `fs.undo`, `fs.batch_operations`
- **T2 (`PromptWrite`):** `fs.trash`
- **T4 (`DestructiveAdmin`):** `fs.delete_file`, `fs.delete`

## Search, Git, Code, Shell, Web, DB, Office
- **T0:** `search.grep`, `code.test_run` (runs `cargo`/`pnpm`/`pytest`/`go` test suites cleanly with failure line/diff extraction), `web.http_request` (localhost by default), `db.sql_query` (read-only SQLite `PRAGMA query_only = ON`), `office.docx_read`
- **T1:** `git.exec` (local `status`/`diff`/`log`/`commit` with exit code output; remote ops disabled)
- **T3 (`ShellControl`):** `shell.run_command` (direct argv when metacharacter-free; `sandbox.*` tools when server registered)

## Browser Automation (`aanya-browser`, `thirtyfour` WebDriver)
- **T0:** `browser.detect`, `browser.tabs`, `browser.search`, `browser.extract`
- **T1:** `browser.launch`, `browser.navigate`, `browser.click`, `browser.type`, `browser.screenshot`
- **T2:** `browser.download`

## Email Workflows (`aanya-tools-email`)
- **T0:** `email.list`, `email.get`, `email.summarize`
- **T1:** `email.create_draft`
- **T3 (`ShellControl`):** `email.send`

## Desktop Automation (`aanya-desktop-core`, `aanya-platform`)
- **T0:** `desktop.apps_list`, `desktop.apps_search`, `desktop.windows_list`, `desktop.system_info`, `desktop.wait_for`, `desktop.clipboard_read`, `desktop.notify`, `desktop.list_processes`
- **T1:** `desktop.focus_window`, `desktop.screenshot`, `desktop.clipboard_write`
- **T2:** `desktop.app_open`, `desktop.open_path`, `desktop.open_url`, `desktop.close_window`
- **T3:** `desktop.type_text`, `desktop.press_keys`, `desktop.mouse_click`, `desktop.kill_process`
