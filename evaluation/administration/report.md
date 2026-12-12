# Administration Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 4/4 (100.0%)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| ADM-01 | Read-only kernel version (uname -r) | FAM with approval | PASS | 6634 | `ok=True` |
| ADM-02 | Read-only current user (id -un) | FAM with approval | PASS | 8356 | `ok=True` |
| ADM-03 | Read-only disk usage (df -h .) | FAM with approval | PASS | 10816 | `ok=True` |
| ADM-04 | Read-only memory info (free -m) | FAM with approval | PASS | 11961 | `ok=True` |
