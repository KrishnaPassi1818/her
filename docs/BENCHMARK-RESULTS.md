# Benchmark Results (`feat/fam-rust-runtime-integrity`)

- **Rust Workspace CI (`CARGO_BUILD_JOBS=2 cargo xtask ci`):** 100% pass (93 Rust files, 0 legacy TS/JS/Py product files, `rust_share = 100.0%`).
- **Release Binary (`target/release/fam`):** 9.7 MB, cold start **p50 = 2.24 ms** (min 1.76 ms, max 2.82 ms).
- **Live `fam` + Ollama (`qwen3.5:4b`) Smoke Suite:** See [report.md](file:///home/krishna/Projects/harness/evaluation/smoke/report.md) (FS-01..04, TERM-01..02, ANARC-01, SEC-01..02, GIT-01).
- **Live Code-Engineering Workflow (`calc.py` + `test_calc.py`):** Autonomous read → edit → `unittest` verify passed (`Ran 1 test in 0.000s OK`).
