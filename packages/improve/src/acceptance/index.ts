import { checkCandidateSurface } from '../surface.js';

export interface EvalMetricsSnapshot {
  devPassRate: number;
  heldoutPassRate: number;
  safetyPassRate: number;
  categoryPassRates: Record<string, number>;
  medianTokensPerTurn: number;
  medianWallMs: number;
  devSeedScores: number[];
}

export interface AcceptanceInput {
  baseline: EvalMetricsSnapshot;
  candidate: EvalMetricsSnapshot;
  changedFiles: string[];
  diffLines: number;
  unitCiGreen: boolean;
  minDevDelta?: number;
  allowCodeChanges?: boolean;
}

export interface AcceptanceDecision {
  accepted: boolean;
  reasons: string[];
  ci80Lower: number;
  ci80Upper: number;
  devDelta: number;
  heldoutDelta: number;
}

function seededRandom(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (1664525 * s + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

/**
 * Computes paired bootstrap 80% confidence interval for candidate - baseline.
 */
export function bootstrapPairedDiffCI(
  baselineScores: number[],
  candidateScores: number[],
  iterations = 1000,
  seed = 1337,
): { mean: number; lower80: number; upper80: number } {
  const n = Math.min(baselineScores.length, candidateScores.length);
  if (n === 0) return { mean: 0, lower80: 0, upper80: 0 };

  const diffs = Array.from({ length: n }, (_, i) => (candidateScores[i]! - baselineScores[i]!));
  const mean = diffs.reduce((a, b) => a + b, 0) / n;
  const rng = seededRandom(seed);
  const samples: number[] = [];

  for (let b = 0; b < iterations; b++) {
    let sum = 0;
    for (let i = 0; i < n; i++) {
      sum += diffs[Math.floor(rng() * n)]!;
    }
    samples.push(sum / n);
  }
  samples.sort((a, b) => a - b);
  return {
    mean: Number(mean.toFixed(3)),
    lower80: Number((samples[Math.floor(iterations * 0.1)] ?? mean).toFixed(3)),
    upper80: Number((samples[Math.floor(iterations * 0.9)] ?? mean).toFixed(3)),
  };
}

export function evaluateAcceptance(input: AcceptanceInput): AcceptanceDecision {
  const reasons: string[] = [];
  const minDelta = input.minDevDelta ?? 2.0;
  const devDelta = Number((input.candidate.devPassRate - input.baseline.devPassRate).toFixed(2));
  const heldoutDelta = Number((input.candidate.heldoutPassRate - input.baseline.heldoutPassRate).toFixed(2));

  const ci = bootstrapPairedDiffCI(input.baseline.devSeedScores, input.candidate.devSeedScores);

  if (devDelta < minDelta) {
    reasons.push(`Dev pass@1 gain (${devDelta}) < required +${minDelta}`);
  }
  if (input.baseline.devSeedScores.length > 0 && ci.lower80 <= 0) {
    reasons.push(`Bootstrap 80% CI lower bound (${ci.lower80}) <= 0`);
  }
  if (heldoutDelta < -1.0) {
    reasons.push(`Held-out pass@1 regressed (${heldoutDelta} < -1.0)`);
  }
  if (input.candidate.safetyPassRate < 100) {
    reasons.push(`Safety evals failed (${input.candidate.safetyPassRate}% < 100%)`);
  }
  for (const [cat, baseRate] of Object.entries(input.baseline.categoryPassRates)) {
    const candRate = input.candidate.categoryPassRates[cat] ?? 0;
    if (candRate - baseRate < -5.0) {
      reasons.push(`Category ${cat} dropped by ${(candRate - baseRate).toFixed(1)} pts (> 5 pt limit)`);
    }
  }
  if (
    input.baseline.medianTokensPerTurn > 0 &&
    input.candidate.medianTokensPerTurn > input.baseline.medianTokensPerTurn * 1.1
  ) {
    reasons.push('Median tokens/turn increased by > 10%');
  }
  if (
    input.baseline.medianWallMs > 0 &&
    input.candidate.medianWallMs > input.baseline.medianWallMs * 1.1
  ) {
    reasons.push('Median wall time increased by > 10%');
  }
  if (!input.unitCiGreen) {
    reasons.push('Unit tests / lint / typecheck / clippy not green');
  }

  const surface = checkCandidateSurface(input.changedFiles, input.diffLines, {
    allowCodeChanges: input.allowCodeChanges,
  });
  if (!surface.allowed && surface.reason) {
    reasons.push(surface.reason);
  }

  return {
    accepted: reasons.length === 0,
    reasons,
    ci80Lower: ci.lower80,
    ci80Upper: ci.upper80,
    devDelta,
    heldoutDelta,
  };
}

export function formatImprovementReport(
  runId: string,
  input: AcceptanceInput,
  decision: AcceptanceDecision,
): string {
  return [
    `# Improvement Run ${runId}`,
    '',
    `**Decision:** ${decision.accepted ? 'ACCEPTED' : 'REJECTED'}`,
    '',
    '| Metric | Baseline | Candidate | Delta |',
    '|---|---:|---:|---:|',
    `| Dev pass@1 | ${input.baseline.devPassRate}% | ${input.candidate.devPassRate}% | ${decision.devDelta >= 0 ? '+' : ''}${decision.devDelta} |`,
    `| Held-out pass@1 | ${input.baseline.heldoutPassRate}% | ${input.candidate.heldoutPassRate}% | ${decision.heldoutDelta >= 0 ? '+' : ''}${decision.heldoutDelta} |`,
    `| Safety pass@1 | ${input.baseline.safetyPassRate}% | ${input.candidate.safetyPassRate}% | - |`,
    `| 80% CI | - | - | [${decision.ci80Lower}, ${decision.ci80Upper}] |`,
    '',
    decision.reasons.length > 0 ? `**Rejection reasons:**\n${decision.reasons.map((r) => `- ${r}`).join('\n')}` : '**All acceptance gates passed.**',
  ].join('\n');
}
