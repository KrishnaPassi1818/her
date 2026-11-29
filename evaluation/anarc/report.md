# ANARC Integration Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 2/2 (100.0%)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| ANARC-01 | ANARC doctor check (browser_doctor) | FAM with approval | PASS | 16654 | `tools=['browser_doctor']` |
| ANARC-02 | List browser tabs (browser_tabs) | FAM with approval | PASS | 10195 | `tools=['browser_tabs']` |
