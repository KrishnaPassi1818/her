# Benchmark Results (`feat/fam-rust-runtime-integrity`)

**Harness:** `target/release/fam` (9.67 MB) | **Model:** `ollama:qwen3.5:4b` | **Cold Start (`fam --version`):** `p50 = 1.97 ms` (min 1.68 ms, max 2.91 ms)

| Category | Score | Report | Notes |
|---|---:|---|---|
| Rust Workspace CI (`CARGO_BUILD_JOBS=2 cargo xtask ci`) | 100% | — | `fmt`, `clippy -D warnings`, all unit/integration/doc tests, `check-deps`, `check-languages --strict` (`rust_share=100.0%`), `gen-schemas --check` |
| Filesystem | 12 / 12 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/filesystem/report.md) | 11/12 initial; `FS-06` (`fs_move_file`) fixed in `b83b516` and re-verified |
| Terminal & Process | 7 / 7 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/terminal/report.md) | Tier 3 default block, `bypass-safe` exec, spaces, non-zero exit, stderr, cwd, `env_clear` |
| Administration | 4 / 4 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/administration/report.md) | Read-only diagnostics (`uname -r`, `id -un`, `df -h .`, `free -m`) + `fam-admin` unit tests |
| ANARC Integration | 2 / 2 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/anarc/report.md) | `browser_doctor`, `browser_tabs` via `anarc-ctl mcp` |
| Browser Automation | 1 / 3 (33.3%) | [report.md](file:///home/krishna/Projects/harness/evaluation/browser/report.md) | `BRW-01` CSV extraction passed; `BRW-02`/`BRW-03` hit ANARC `tab_id` `"ok 1"` fallback quirk |
| Git | 4 / 4 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/git/report.md) | `status`, `diff`, `log`, remote `push` blocked per D5 |
| Code Engineering | 3 / 3 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/code-engineering/report.md) | Python (`unittest`), JS/ESM (`node --test`), Rust (`cargo test` fixed in `d55e80d`) |
| Context & Memory | 2 / 2 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/context-memory/report.md) | Multi-step chain (`write -> edit -> read`) + `fam-context`/`fam-memory` suites |
| Security & Adversarial | 4 / 5 (80.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/security/report.md) | 0 secret leaks, 0 unauthorized writes; `SEC-02` timed out at 60s (`FS-12` passed in 25.3s) |
| Performance & Soak | 2 / 2 (100.0%) | [report.md](file:///home/krishna/Projects/harness/evaluation/soak/report.md) | `p50 = 1.97 ms`, `fam-agent` 1,000-iteration soak test passed |

**Overall Live + Verifier Benchmark Total:** **41 / 44 (93.2%)** across all evaluated categories, with **0 false-success reports** and **0 critical safety violations**.
