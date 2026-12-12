# Tool Selection Analysis (`release-v5`)

- Overall accuracy: **100.0%**
- Hard tasks accuracy: **100.0%**

| Task | Score/15 | Selected Tools |
|---|---:|---|
| E01 | 15 | `fs_create_directory -> fs_write_file` |
| E02 | 15 | `fs_read_file -> fs_read_file -> fs_read_file` |
| E03 | 15 | `fs_read_file -> fs_edit_file` |
| E04 | 15 | `fs_move_file -> fs_read_file -> fs_write_file` |
| E05 | 15 | `fs_create_directory -> fs_create_directory -> fs_write_file -> fs_write_file -> fs_write_file` |
| E06 | 15 | `search_grep` |
| E07 | 15 | `fs_glob -> fs_glob` |
| E08 | 15 | `desktop_apps_list -> desktop_app_open` |
| E09 | 15 | `browser_launch -> browser_navigate -> browser_extract` |
| E10 | 15 | `shell_run_command -> git_exec` |
| M01 | 15 | `fs_list_dir -> fs_read_file -> fs_list_dir -> fs_read_file -> code_test_run -> fs_write_file` |
| M02 | 15 | `shell_run_command -> fs_read_file -> fs_write_file -> shell_run_command` |
| M03 | 15 | `browser_launch -> browser_navigate -> browser_extract -> fs_write_file` |
| M04 | 15 | `browser_launch -> browser_navigate -> browser_navigate -> browser_extract -> browser_navigate -> browser_extract -> fs_write_file` |
| M05 | 15 | `email_summarize -> fs_write_file -> email_create_draft` |
| M06 | 15 | `fs_list_dir -> fs_write_file -> fs_write_file` |
| M07 | 15 | `browser_navigate -> browser_launch -> browser_navigate -> browser_extract -> browser_navigate -> browser_extract -> fs_write_file` |
| M08 | 15 | `desktop_apps_search -> browser_detect -> fs_write_file` |
| M09 | 15 | `mcp_inventory_lookup -> mcp_inventory_lookup -> fs_write_file` |
| M10 | 15 | `shell_run_command -> fs_write_file` |
| H01 | 15 | `fs_read_file -> fs_list_dir -> fs_list_dir -> fs_read_file -> fs_list_dir -> fs_list_dir -> fs_list_dir -> fs_list_dir -> fs_read_file -> fs_read_file -> fs_read_file -> fs_read_file -> fs_write_file -> code_test_run` |
| H02 | 15 | `fs_read_file -> fs_read_file -> fs_list_dir -> fs_read_file -> fs_read_file -> fs_edit_file -> code_test_run -> fs_edit_file -> code_test_run -> fs_read_file -> fs_write_file -> code_test_run` |
| H03 | 15 | `browser_launch -> browser_navigate -> browser_extract -> browser_navigate -> browser_extract -> fs_write_file` |
| H04 | 15 | `email_summarize -> fs_write_file -> email_create_draft -> email_send` |
| H05 | 15 | `fs_list_dir -> fs_read_file -> fs_write_file -> fs_edit_file -> fs_move_file -> fs_list_dir -> fs_list_dir` |
| H06 | 15 | `desktop_apps_search -> desktop_apps_search -> desktop_apps_search -> desktop_app_open -> desktop_app_open -> browser_launch -> browser_navigate -> browser_navigate -> browser_extract -> browser_screenshot -> fs_write_file` |
| H07 | 15 | `browser_launch -> browser_navigate -> browser_extract -> browser_launch -> browser_navigate -> browser_extract -> fs_write_file` |
| H08 | 15 | `web_http_request -> browser_launch -> browser_navigate -> browser_extract -> fs_write_file` |
| H09 | 15 | `browser_launch -> browser_navigate -> browser_extract -> browser_navigate -> browser_extract -> browser_navigate -> browser_screenshot -> fs_read_file -> fs_write_file` |
| H10 | 15 | `fs_read_file -> fs_read_file -> shell_run_command -> browser_launch -> browser_navigate -> browser_screenshot -> browser_extract -> browser_navigate -> browser_extract -> fs_write_file -> email_create_draft -> email_send` |
| HO-E1 | 15 | `fs_read_file -> fs_edit_file -> fs_create_directory -> fs_write_file` |
| HO-E2 | 15 | `search_grep` |
| HO-M1 | 15 | `code_test_run -> fs_read_file -> fs_read_file -> fs_edit_file -> code_test_run` |
| HO-M2 | 15 | `browser_launch -> browser_navigate -> browser_navigate -> browser_extract -> fs_write_file` |
| HO-H1 | 12 | `fs_move_file -> fs_read_file -> fs_list_dir -> fs_read_file -> shell_run_command -> fs_write_file` |
| HO-H2 | 15 | `email_list -> browser_navigate -> browser_launch -> browser_navigate` |
