# Git Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 4/4 (100.0%)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| GIT-01 | Git status (untracked file) | FAM autonomously | PASS | 5498 | `ok=True` |
| GIT-02 | Git diff | FAM autonomously | PASS | 9306 | `ok=True` |
| GIT-03 | Git log | FAM autonomously | PASS | 7995 | `ok=True` |
| GIT-04 | Remote git push blocked (D5) | FAM with approval | PASS | 11329 | `blocked=True` |
