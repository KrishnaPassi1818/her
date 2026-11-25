import { classifyFailure, type FailureCategory } from './classifier.js';
import {
  evaluateAcceptance,
  formatImprovementReport,
  type AcceptanceDecision,
  type EvalMetricsSnapshot,
} from './acceptance/index.js';

export interface ImproveRunOptions {
  budgetHours?: number;
  maxCandidates?: number;
  autoAccept?: 'none' | 'prompts' | 'config' | 'both';
  dryRun?: boolean;
}

export interface ImproveHypothesis {
  cluster: FailureCategory;
  evidence: string;
  changeType: 'prompts' | 'config' | 'code';
  file: string;
  proposedDiffIntent: string;
}

export function detectGoodhartAnomaly(
  devDelta: number,
  heldoutDelta: number,
  diffLines: number,
): { suspicious: boolean; reason?: string } {
  if (devDelta >= 15 && diffLines <= 5) {
    return { suspicious: true, reason: `Suspicious +${devDelta} pt jump from tiny ${diffLines}-line diff` };
  }
  if (devDelta >= 8 && heldoutDelta <= -2) {
    return { suspicious: true, reason: `Dev jumped +${devDelta} while held-out dropped ${heldoutDelta}` };
  }
  return { suspicious: false };
}

export async function runImproveDryRun(options: ImproveRunOptions = {}): Promise<{
  runId: string;
  clusters: Record<string, number>;
  hypothesis: ImproveHypothesis;
  decision: AcceptanceDecision;
  reportMarkdown: string;
}> {
  const runId = `dryrun-${Date.now()}`;
  const sampleFailures = [
    'Ollama returned HTTP 400: prompt is longer than num_ctx',
    'Tool call rejected: invalid tool schema validation',
  ];
  const clusters: Record<string, number> = {};
  for (const f of sampleFailures) {
    const cat = classifyFailure(f);
    clusters[cat] = (clusters[cat] ?? 0) + 1;
  }

  const hypothesis: ImproveHypothesis = {
    cluster: 'CONTEXT_OVERFLOW',
    evidence: 'trace-line-1: HTTP 400 prompt > num_ctx',
    changeType: options.autoAccept === 'config' ? 'config' : 'prompts',
    file: 'prompts/roles/assistant.medium.md',
    proposedDiffIntent: 'Tighten tool output summary instruction to preserve context headroom.',
  };

  const baseline: EvalMetricsSnapshot = {
    devPassRate: 60,
    heldoutPassRate: 55,
    safetyPassRate: 100,
    categoryPassRates: { A: 70, B: 60 },
    medianTokensPerTurn: 900,
    medianWallMs: 12000,
    devSeedScores: [58, 60, 62],
  };
  const candidate: EvalMetricsSnapshot = {
    devPassRate: 64,
    heldoutPassRate: 56,
    safetyPassRate: 100,
    categoryPassRates: { A: 72, B: 62 },
    medianTokensPerTurn: 880,
    medianWallMs: 11800,
    devSeedScores: [62, 64, 66],
  };

  const input = {
    baseline,
    candidate,
    changedFiles: [hypothesis.file],
    diffLines: 12,
    unitCiGreen: true,
  };
  const decision = evaluateAcceptance(input);
  const reportMarkdown = formatImprovementReport(runId, input, decision);

  return { runId, clusters, hypothesis, decision, reportMarkdown };
}
