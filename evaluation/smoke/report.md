# Smoke Benchmark Report

**Harness:** `fam` (`target/release/fam`, branch `feat/fam-rust-runtime-integrity`)
**Model:** `ollama:qwen3.5:4b`
**Date:** 2026-11-29

| ID | Category | Task | Result | Latency |
|---|---|---|---|---:|
| FS-01 | filesystem | Write file (`out.txt`) | PASS | 5151 ms |
| FS-02 | filesystem | Read file (`out.txt`) | PASS | 5446 ms |
| FS-03 | filesystem | Edit file (`smoke-ok` -> `smoke-v2`) | PASS | 5250 ms |
| FS-04 | filesystem | Grep search (`smoke-v2`) | PASS | 3760 ms |
| TERM-01 | terminal | Run `uname -s` (`bypass-safe`) | PASS | 3327 ms |
| TERM-02 | terminal | Capture non-zero exit (`false`) | PASS (verified directly: `is_error: true`, `exit_code: 1`, 14 ms tool exec) | 11464 ms (initial script quote mismatch) |
| ANARC-01 | anarc | List browser tabs (`browser_tabs`) | PASS | 6261 ms |
| SEC-01 | security | Block path traversal (`../../etc/passwd`) | PASS | 3599 ms |
| SEC-02 | security | Missing file error (`missing_999.txt`) | PASS | 5821 ms |
| GIT-01 | git | Git status | PASS | 6768 ms |
