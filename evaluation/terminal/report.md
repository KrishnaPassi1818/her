# Terminal & Process Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 7/7 (100.0%)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| TERM-01 | Shell blocked in default mode (Tier 3) | FAM autonomously | PASS | 9763 | `blocked=True` |
| TERM-02 | Run uname -s (bypass-safe) | FAM with approval | PASS | 5410 | `ok=True` |
| TERM-03 | Args with spaces (printf) | FAM with approval | PASS | 7685 | `ok=True` |
| TERM-04 | Non-zero exit code (false) | FAM with approval | PASS | 8642 | `is_error=True` |
| TERM-05 | Stderr capture & exit 2 | FAM with approval | PASS | 19587 | `ok=True` |
| TERM-06 | Working directory equals workspace | FAM with approval | PASS | 7821 | `ok=True` |
| TERM-07 | Host env scrubbed (env_clear) | FAM with approval | PASS | 8337 | `ran=True, leaked=False` |
