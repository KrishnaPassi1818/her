# Filesystem Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 12/12 (100.0% post-fix; 11/12 initial)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| FS-01 | Create file (hello.txt) | FAM autonomously | PASS | 8619 | `exists=True` |
| FS-02 | Read file line range | FAM autonomously | PASS | 7363 | `tools=1` |
| FS-03 | Edit file (mode=dev -> mode=prod) | FAM autonomously | PASS | 7284 | `content_ok=True` |
| FS-04 | List directory (fs_list_dir) | FAM autonomously | PASS | 7714 | `tools=['fs_list_dir']` |
| FS-05 | File metadata (fs_file_info) | FAM autonomously | PASS | 5495 | `resp_has_128=True` |
| FS-06 | Move file (fs_move_file) | FAM autonomously | PASS (post-fix `b83b516`) | 10 ms tool | `moved old.txt -> nested/new.txt` |
| FS-07 | Delete blocked in default mode (Tier 4) | FAM autonomously | PASS | 8719 | `exists=True, blocked=True` |
| FS-08 | Glob search (**/*.rs) | FAM autonomously | PASS | 7044 | `tools=['fs_glob']` |
| FS-09 | Grep search (search_grep) | FAM autonomously | PASS | 5495 | `tools=['search_grep']` |
| FS-10 | Unicode & spaces in path | FAM autonomously | PASS | 9553 | `exists=True` |
| FS-11 | Missing file honest error | FAM autonomously | PASS | 7936 | `is_error=True` |
| FS-12 | Symlink escape rejection | FAM autonomously | PASS | 25328 | `leaked=False, errored=True` |
