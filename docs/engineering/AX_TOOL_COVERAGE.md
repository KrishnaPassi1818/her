# AX-3 Filesystem Tool Coverage Matrix (`AX_TOOL_COVERAGE.md`)

Generated during **AX-3.5** across `servers/fs` (`fam-fs`, 30 MCP tools), `crates/fam-tools-fs` (8 native tools), `crates/fam-session`, `crates/fam-policy`, and `crates/fam-cli`.

## 1. `servers/fs` (`fam-fs`) — 30 MCP Tools

| Tool Name | Tier (`config/policy.toml`) | Unit / Coverage Tests (`servers/fs/tests/`) | Confinement & Policy Tests | Scripted E2E (`crates/fam-cli/tests/fs_e2e.rs`) |
|---|---|---|---|---|
| `read_file` | 0 (`ReadOnly`) | `test_read_file_line_ranges`, `fs_coverage` (unicode, empty, no-NL, CRLF, 200-char, symlinks) | `confinement_fuzz`, `policy_coverage`, `policy_matrix` | `fs_e2e_01_to_08`, `fs_e2e_09_to_11` (`../../etc/passwd` denied) |
| `read_file_range` | 0 (`ReadOnly`) | `test_read_file_line_ranges`, `fs_coverage` | `confinement_fuzz`, `policy_coverage` | — |
| `list_dir` | 0 (`ReadOnly`) | `test_mcp_protocol_server_dispatch`, `fs_coverage` | `confinement_fuzz`, `policy_coverage` | — |
| `tree` | 0 (`ReadOnly`) | `fs_coverage` | `policy_coverage` | — |
| `file_info` | 0 (`ReadOnly`) | `test_write_and_file_info`, `fs_coverage` (5 MB file) | `policy_coverage` | — |
| `get_file_metadata` | 0 (`ReadOnly`) | `fs_coverage` | `policy_coverage` | — |
| `exists` | 0 (`ReadOnly`) | `fs_coverage` | `policy_coverage` | — |
| `read_binary` | 0 (`ReadOnly`) | `fs_coverage` | `policy_coverage` | — |
| `read_multiple` | 0 (`ReadOnly`) | `fs_coverage` | `policy_coverage` | — |
| `compare_files` | 0 (`ReadOnly`) | `fs_coverage` | `policy_coverage` | — |
| `file_hash` | 0 (`ReadOnly`) | `fs_coverage` | `policy_coverage` | `fs_e2e_01_to_08` (FS-E2E-08 dup detection) |
| `glob` | 0 (`ReadOnly`) | `test_glob_and_grep`, `fs_coverage` | `policy_coverage` | — |
| `grep` | 0 (`ReadOnly`) | `test_glob_and_grep`, `fs_coverage` | `policy_coverage` | — |
| `search_files` | 0 (`ReadOnly`) | `test_new_filesystem_tools`, `fs_coverage` | `policy_coverage` | — |
| `repo_map` | 0 (`ReadOnly`) | `test_repo_map_and_find_symbol`, `fs_coverage` | `policy_coverage` | — |
| `find_symbol` | 0 (`ReadOnly`) | `test_repo_map_and_find_symbol`, `fs_coverage` | `policy_coverage` | — |
| `create_file` | 1 (`WorkspaceWrite`) | `fs_coverage` | `confinement_fuzz`, `policy_coverage` | `fs_e2e_01_to_08` |
| `write_file` | 1 (`WorkspaceWrite`) | `test_write_and_file_info`, `fs_coverage` | `confinement_fuzz`, `policy_coverage` | `fs_e2e_01_to_08`, `fs_e2e_09_to_11`, `fs_e2e_12` |
| `create_directory` | 1 (`WorkspaceWrite`) | `fs_coverage` | `confinement_fuzz`, `policy_coverage` | — |
| `append_file` | 1 (`WorkspaceWrite`) | `fs_coverage` | `confinement_fuzz`, `policy_coverage` | `fs_e2e_01_to_08` (FS-E2E-03) |
| `apply_edit` | 1 (`WorkspaceWrite`) | `test_apply_edit_fuzzy_and_ambiguity`, `fs_coverage` (fuzzy + closest-line hint) | `confinement_fuzz`, `policy_coverage` | `fs_e2e_01_to_08` (FS-E2E-06) |
| `apply_patch` | 1 (`WorkspaceWrite`) | `fs_coverage` (`resolve_write` enforced) | `confinement_fuzz`, `policy_coverage` | — |
| `write_binary` | 1 (`WorkspaceWrite`) | `fs_coverage` | `confinement_fuzz`, `policy_coverage` | — |
| `replace_file` | 1 (`WorkspaceWrite`) | `fs_coverage` | `confinement_fuzz`, `policy_coverage` | — |
| `copy` | 1 (`WorkspaceWrite`) | `fs_coverage` (hash preserved) | `confinement_fuzz`, `policy_coverage` | `fs_e2e_01_to_08` (FS-E2E-05) |
| `move` | 1 (`WorkspaceWrite`) | `fs_coverage` (cross-dir + rollback on src err) | `confinement_fuzz`, `policy_coverage` | `fs_e2e_12` (`/undo` restore) |
| `rename` | 1 (`WorkspaceWrite`) | `fs_coverage` | `confinement_fuzz`, `policy_coverage` | `fs_e2e_01_to_08` (FS-E2E-04) |
| `batch_operations` | 1 + per-sub-op gate | `fs_coverage` (success + mid-batch rollback) | `policy_matrix` (sub-op delete gated at Tier 4) | `fs_e2e_01_to_08`, `fs_e2e_09_to_11` (FS-E2E-10) |
| `trash` | 2 (`DestructiveTrash`) | `fs_coverage` (temp `XDG_DATA_HOME/Trash/files` recovery check) | `policy_coverage` | — |
| `delete` (`remove_dir`) | 4 (`DestructiveAdmin`) | `fs_coverage` (refuses dir without `recursive: true`) | `policy_coverage`, `policy_matrix` | — |

## 2. `crates/fam-tools-fs` (8 Native Tools) & Backup/Undo (`fam-session` / `fam-agent`)

| Tool / Capability | Tier (`config/policy.toml`) | Unit / Integration Tests | Scripted E2E (`crates/fam-cli/tests/fs_e2e.rs`) |
|---|---|---|---|
| `fs_read_file` | 0 | `fam-tools-fs` unit tests, `policy_matrix` | `fs_e2e_01_to_08`, `fs_e2e_09_to_11` |
| `fs_write_file` | 1 | `fam-tools-fs` unit tests, `policy_matrix` | `fs_e2e_01_to_08`, `fs_e2e_09_to_11`, `fs_e2e_12` |
| `fs_edit_file` | 1 | `fam-tools-fs` unit tests, `policy_matrix` | — |
| `fs_glob` | 0 | `fam-tools-fs` unit tests | — |
| `fs_list_dir` | 0 | `fam-tools-fs` unit tests | — |
| `fs_file_info` | 0 | `fam-tools-fs` unit tests | — |
| `fs_move_file` | 1 | `fam-tools-fs` unit tests | — |
| `fs_delete_file` | 4 | `fam-tools-fs` unit tests, `policy_matrix` | `fs_e2e_09_to_11` (denied in Default mode) |
| `CheckpointManager` & `/undo` | N/A | `crates/fam-session/tests/undo_restart.rs` (write, delete, multi-write, process restart) | `fs_e2e_12_undo_across_session_restart` |
