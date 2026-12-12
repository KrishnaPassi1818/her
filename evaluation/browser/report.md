# Browser Automation Benchmark Report

**Harness:** `target/release/fam` | **Model:** `ollama:qwen3.5:4b` | **Score:** 1/3 (33.3%)

| ID | Task | Execution Mode | Result | Latency (ms) | Verification Detail |
|---|---|---|---|---:|---|
| BRW-01 | Navigate & extract catalogue to CSV | FAM with approval | PASS | 27759 | `visited=True, csv_ok=True` |
| BRW-02 | Navigate & extract fact (page2.html) | FAM with approval | FAIL | 18333 | `visited=True, fact_ok=False` |
| BRW-03 | Form page snapshot (browser_see) | FAM with approval | FAIL | 22127 | `visited=True, saw=False` |
