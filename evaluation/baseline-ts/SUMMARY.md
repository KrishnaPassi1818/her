# TypeScript Baseline Summary (`R-P0-05`, 2026-11-27)

Measured on branch `rust/P0-audit-oracle` (`AMD Ryzen 7 7435HS`, `23.1 GB RAM`, `NVIDIA RTX 4050 6GB`, `Node v22.23.4`, `Rust 1.98.1`, `Ollama 0.40.7`).

## 1. Runtime & Memory Profile (`evaluation/baseline-ts/profile.json`)

| Metric | Measured TS Baseline | Rust Target (§8) |
|---|---:|---|
| Cold start (`fam --version`) | **262.95 ms** | ≥ 5× faster (< 100 ms; target ~50 ms) |
| Config load (`loadConfig()`) | **5.56 ms** | < 2 ms |
| Per-turn non-model overhead (p50 / p95) | **0.19 ms / 2.43 ms** | < 2 ms p50 |
| `fam-fs` MCP stdio init | **8.95 ms** | < 200 µs (in-process dispatch) |
| Ollama warm TTFT (`qwen3.5:4b`) | **138.09 ms** | GPU-bound (unchanged) |
| Idle / post-profile RSS | **128.8 MB** | ≥ 60% lower (< 50 MB) |
| Installed `node_modules` + TS `dist/` | **310 MB** + **6.0 MB** | Single `fam` binary ≤ 40 MB (release, stripped) |

## 2. Eval & Model Baselines (from `evaluation/baseline/2026-11-25.json`)

- **Local Qwen stack (ADR-009)**:
  - GPU worker: `ollama:qwen3.5:4b` (`num_ctx=8192`, 100% tool-call JSON validity, 90% tool selection, 51.4 tok/s, 4,665 MiB VRAM, 0 CPU spill)
  - CPU router/compactor: `ollama:qwen2.5:1.5b`
  - Embeddings: `nomic-embed-text:latest`
- **25-task benchmark**: `16/25 (64.0%)` at `num_ctx=4096` (3 failures were HTTP 400 prompt-too-long before `num_ctx=8192` alignment in Phase 2).
- **72-task offline suite (`evals/splits.json`)**: 72/72 oracle pass, 72/72 null-solution fail (verified in Phase 5).
- **V3 benchmark**: 314 tasks + 61 holdout tasks (verified in `reports/v3/`).

## 3. Gaps / Notes
- 1h soak RSS slope and 3-seed 72-task live Qwen pass@1 will be recorded when running full live evals in P8 (`R-P8-06`) side-by-side with the Rust binary.
