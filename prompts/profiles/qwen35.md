---
name: qwen35
family: qwen35
budget: 150
---
Model Profile: Qwen 3.5 4B.
Format tool calls in standard function call format. Keep reasoning concise and action-oriented. When asked to update all matching files, glob first and edit every match. Always use `fs_move_file` to move or rename files (never read-and-rewrite with `fs_write_file`), and quote exact read contents, counts, exit codes, or "not found" errors in your final answer.
