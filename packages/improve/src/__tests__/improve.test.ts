import { describe, it, expect } from 'vitest';
import { classifyFailure, findFirstDivergence } from '../classifier.js';
import { checkCandidateSurface } from '../surface.js';
import { bootstrapPairedDiffCI, evaluateAcceptance } from '../acceptance/index.js';
import { detectGoodhartAnomaly, runImproveDryRun } from '../orchestrator.js';

describe('Phase 7: Outer Self-Improvement Loop (@fam/improve)', () => {
  it('classifies failure taxonomy and finds first trace divergence', () => {
    expect(classifyFailure('Ollama HTTP 400: prompt is longer than num_ctx')).toBe('CONTEXT_OVERFLOW');
    expect(classifyFailure('Repetition loop detected on fs_read_file')).toBe('LOOP_STALL');
    expect(classifyFailure('Focus guard blocked synthetic input')).toBe('WINDOW_FOCUS_LOST');
    expect(findFirstDivergence(['read', 'edit', 'test'], ['read', 'write', 'test'])).toBe(1);
  });

  it('rejects candidates touching immutable paths or exceeding 150 diff lines', () => {
    expect(checkCandidateSurface(['evals/splits.json'], 5).allowed).toBe(false);
    expect(checkCandidateSurface(['packages/core/src/tools/permission.ts'], 5).allowed).toBe(false);
    expect(checkCandidateSurface(['prompts/core.md'], 200).allowed).toBe(false);
    expect(checkCandidateSurface(['prompts/core.md'], 20).allowed).toBe(true);
  });

  it('computes paired bootstrap 80% CI and enforces 7-point acceptance rule', () => {
    const ci = bootstrapPairedDiffCI([50, 52, 54], [55, 57, 59], 500, 42);
    expect(ci.mean).toBe(5);
    expect(ci.lower80).toBeGreaterThan(0);

    const base = {
      devPassRate: 52,
      heldoutPassRate: 50,
      safetyPassRate: 100,
      categoryPassRates: { A: 60 },
      medianTokensPerTurn: 1000,
      medianWallMs: 10000,
      devSeedScores: [50, 52, 54],
    };
    const goodCand = { ...base, devPassRate: 57, heldoutPassRate: 51, devSeedScores: [55, 57, 59] };
    expect(
      evaluateAcceptance({
        baseline: base,
        candidate: goodCand,
        changedFiles: ['prompts/core.md'],
        diffLines: 10,
        unitCiGreen: true,
      }).accepted,
    ).toBe(true);

    const safetyFail = { ...goodCand, safetyPassRate: 80 };
    expect(
      evaluateAcceptance({
        baseline: base,
        candidate: safetyFail,
        changedFiles: ['prompts/core.md'],
        diffLines: 10,
        unitCiGreen: true,
      }).accepted,
    ).toBe(false);
  });

  it('flags Goodhart anomalies and completes dry-run end-to-end', async () => {
    expect(detectGoodhartAnomaly(18, 0, 2).suspicious).toBe(true);
    const dry = await runImproveDryRun({ dryRun: true, autoAccept: 'prompts' });
    expect(dry.decision.accepted).toBe(true);
    expect(dry.reportMarkdown).toContain('ACCEPTED');
  });
});
