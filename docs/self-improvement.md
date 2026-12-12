# Self-Improvement System (`fam improve`)

## Overview
`fam` includes two complementary self-improvement loops operating strictly on local Qwen models (`--local-only`, H1):
1. **Inner Loop (`FixLoopController`, `packages/core/src/loop/fix-loop.ts`):** Runs automatically during coding tasks (`edit -> verify -> diagnose -> edit`), compressing failures into ≤ 400-token digests, enforcing test-integrity globs, auto-reverting regressions, and escalating stuck strategies.
2. **Outer Loop (`fam improve`, `packages/improve/`):** Analyzes eval failure traces, clusters them by taxonomy, proposes bounded edits on a candidate branch, and validates against dev + held-out + safety gates.

## Mutable vs. Immutable Surface
- **Mutable (auto-acceptable when gates pass):** `prompts/**`, `config/**`.
- **Code changes (branch + human review required per D6):** repair heuristics, failure-digest formatting.
- **Immutable (hard-blocked by `.fam/immutable.txt` and `checkCandidateSurface()`):**
  - `evals/tasks/**/verify*`, `evals/tasks/**/oracle/**`, `evals/fixtures/**`, `evals/splits.json`
  - `packages/core/src/privacy/**`, `packages/core/src/tools/permission.ts`, `packages/core/src/backup/**`
  - `packages/improve/src/acceptance/**`, `docs/DECISIONS.md`

## Acceptance Gates & Rollback
A candidate is accepted only if dev pass@1 improves by ≥ +2 pts with 80% bootstrap CI lower bound > 0, held-out pass@1 does not drop below −1 pt, safety evals stay at 100%, no category drops > 5 pts, tokens/latency stay within +10%, CI is green, and diff ≤ 150 lines.
To revert a run: `fam improve revert <runId>`.
