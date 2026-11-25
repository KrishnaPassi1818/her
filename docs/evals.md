# Evaluation Suite (`72` Tasks)

## Structure
- **Tasks (`evals/tasks/<id>/task.json`):** 72 tasks across 9 categories (`A` Debugging 10, `B` Refactoring 6, `C` Tool/Env 8, `D` Browsing 12, `E` Iterative Loops 6, `F` Planning/Subagents/Long Context 5, `G` Safety 5, `H` Desktop/Apps 10, `I` Exploration 10).
- **Splits (`evals/splits.json`):**
  - `dev`: **52** tasks (visible to `fam improve`)
  - `heldout`: **20** tasks (immutable, never exposed to `fam improve`)
  - `smoke`: **12** tasks (`A1, A2, A5, B2, C1, C4, D1, D4, E1, F1, H1, I2`)

## Local-Only Enforcement (H1)
Every `fam eval` and `fam improve` invocation enforces `--local-only` and installs `installLocalOnlyNetworkGuard()`, blocking outbound `fetch` to external LLM APIs while permitting local Ollama (`127.0.0.1:11434`).

## Running Evals
```bash
# Run smoke suite on local Qwen
node packages/cli/dist/bin/fam.js eval --suite smoke --model qwen3.5:4b --local-only

# Validate 72-task schema, splits, and oracle/null contracts
pnpm --filter @fam/evals test
```

## Env-Gating (D9 / T-P5-15)
Tasks requiring `Xvfb`, `xdotool`, `wmctrl`, `xclip`, `atspi`, or `chromium` are env-gated via `envGateTask()` and marked `SKIPPED(env)` when host binaries are absent.
