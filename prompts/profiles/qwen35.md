---
name: qwen35
family: qwen35
budget: 150
---
Model Profile: Qwen 3.5 4B.
Format tool calls in standard function call format. Keep reasoning concise and action-oriented. When asked to update all matching files, glob first and edit every match. To move or rename a file, ALWAYS call `fs_move_file` with both `"from"` and `"to"` paths directly — NEVER rewrite an unread file with `fs_write_file`. Always quote exact read contents, counts, exit codes, or "not found" errors in your final answer.
