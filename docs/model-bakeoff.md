# Qwen Model Bake-Off (Phase 0 — T-P0-05)

## Hardware Environment
- **GPU:** NVIDIA GeForce RTX 4050 Laptop GPU (6,141 MiB VRAM)
- **Host:** Linux, 24 GB RAM, 16 vCPUs
- **Runtime:** Ollama (`http://127.0.0.1:11434`), `--local-only` enforced (H1/H2)

## 20-Case Micro-Benchmark Results (`scripts/qwen-bakeoff.ts`)

Each candidate was evaluated at `num_ctx = 8192`, `temperature = 0` on 20 cases (15 tool-selection cases across `fs_read_file`, `fs_grep`, `fs_apply_edit`, `sandbox_run_command`, `git_status`, plus 5 structured edit/command cases):

| Model | `num_ctx` | Tool-Call JSON Validity | Tool Selection | Edit-Apply Success | Avg Speed (tok/s) | VRAM Used (MiB) | CPU Spill |
|---|---:|---:|---:|---:|---:|---:|---|
| `qwen3.5:4b` | 8192 | **100.0%** | **90.0%** | **66.7%** | **51.4** | 4,665 | **No** |
| `qwen2.5-coder:7b` | 8192 | 0.0% | 0.0% | 0.0% | 23.7 | 4,793 | **Yes** |

## Observations & Selection (Decision D1 & D3)
1. **`qwen3.5:4b` (Selected GPU Model for All Agent Roles):** Fits 100% in 6 GB VRAM at `num_ctx = 8192` with zero CPU layer spill, achieves 100% native Ollama tool-call JSON validity, 90% tool selection accuracy, and 51.4 tok/s. Using a single GPU model across assistant/coder/planner/subagent/judge roles eliminates VRAM swap latency (H3).
2. **`qwen2.5-coder:7b` (Rejected):** Spills to CPU at `num_ctx = 8192` on 6 GB VRAM (23.7 tok/s) and failed to emit structured Ollama `tool_calls` in this harness (0% native tool-call validity).
3. **`qwen2.5:1.5b` (Selected CPU Model for Router & Compactor):** ~986 MB footprint, runs concurrently on CPU without evicting `qwen3.5:4b` from GPU VRAM.
4. **`nomic-embed-text:latest` (Selected Embedding Model):** 274 MB, local-only (D2).
5. **`llama3.1:8b`:** Excluded from all default roles (D3).
