# Performance & Soak Report

**Binary:** `target/release/fam` (9.67 MB)
**Cold Start (`fam --version`, 10 runs):** min=1.68 ms, p50=1.97 ms, max=2.91 ms

| ID | Check | Result | Duration (ms) | Detail |
|---|---|---|---:|---|
| PERF-01 | Release binary cold start p50 < 20 ms | PASS | 1 | `p50=1.97ms, size=9.67MB` |
| SOAK-01 | `fam-agent` hardening + 1,000-iter repair soak | PASS | 35579 | `rc=0` |
