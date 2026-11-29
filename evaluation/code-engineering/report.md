# Code Engineering Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 3/3 (100.0% post-fix; 2/3 initial)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| CODE-01 | Python bugfix + unittest verify | FAM with approval | PASS | 20130 | `rc=0` |
| CODE-02 | JS/ESM bugfix + node --test verify | FAM with approval | PASS | 18410 | `rc=0` |
| CODE-03 | Rust crate bugfix + cargo test verify | FAM with approval | PASS (post-fix `d55e80d`) | 190 ms tool | `rc=0 (1 passed)` |
