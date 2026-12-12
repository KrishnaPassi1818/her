# Context & Memory Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 2/2 (100.0%)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| CTX-01 | Multi-step create -> edit -> read chain | FAM autonomously | PASS | 22457 | `tools=['fs_write_file', 'fs_edit_file', 'fs_read_file']` |
| CTX-02 | fam-context & fam-memory unit suites | Verifier (cargo test) | PASS | 14051 | `rc=0` |
