# Rust Performance, Memory & Build Report (`R-P9-01`, `R-P9-02`, 2026-11-27)

Measured on `AMD Ryzen 7 7435HS`, `23.1 GB RAM`, `Omarchy Linux`, `rustc 1.98.1`, `release` profile (`lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `strip = "symbols"`).

| Metric | TS Baseline (`evaluation/baseline-ts/`) | Rust Release (`target/release/fam`) | Target (§8) | Status |
|---|---:|---:|---|---|
| Cold start (`fam --version`, 10 runs) | 262.95 ms | **1.81 ms p50** (1.59–2.62 ms) | ≥ 5× faster (< 100 ms) | **Pass (145× faster)** |
| Idle RSS | 128.8 MB | **14.20 MB** (14,536 KB) | ≥ 60% lower | **Pass (89.0% lower)** |
| Binary / install size | 310 MB `node_modules` + 6.0 MB `dist` | **8.8 MB** (9,222,408 bytes) | ≤ 40 MB | **Pass** |
| Clean release build (`-j 4`) | — | **1m 43s** | ≤ 8 min | **Pass** |
| Workspace test suite (`cargo xtask ci`) | — | **96 tests, < 5s incremental** | < 90s | **Pass** |

## Allocator Note (`R-P9-02`)
- System glibc allocator achieves **1.81 ms** cold start and **14.20 MB** idle RSS; `mimalloc` is not needed at this stage (no RSS/latency bottleneck).
