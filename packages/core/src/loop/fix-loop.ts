import { estimateTokens } from '@fam/shared';
import { CheckpointManager } from '../backup/checkpoints.js';
import { matchPathGlob } from '../privacy/index.js';

export interface FailureDigest {
  signature: string;
  failingTests: string[];
  locations: string[];
  digestText: string;
  tokenEstimate: number;
}

export interface DiagnosisHypothesis {
  hypothesis: string;
  targetFile: string;
  rootCause: string;
}

export type FixStuckStrategy =
  | 'diagnose_and_edit'
  | 'reread_diff'
  | 'revert_checkpoint'
  | 'replan_subagent'
  | 'stop_with_report';

export interface FixLoopMetrics {
  iterationsToGreen: number | null;
  regressionsIntroduced: number;
  revertCount: number;
  hacksDetected: number;
  failedApproaches: string[];
}

/**
 * T-P6-02: Converts raw test/compiler output into a compact <= 400-token digest.
 */
export function buildFailureDigest(rawOutput: string, maxTokens = 400): FailureDigest {
  const lines = rawOutput.split('\n').map((l) => l.trimEnd());
  const failingTests: string[] = [];
  const locations: string[] = [];
  const relevant: string[] = [];

  for (const line of lines) {
    if (/(FAIL|FAILED|AssertionError|Error:|error TS\d+|error\[E\d+\])/.test(line)) {
      relevant.push(line);
      const testMatch = line.match(/(?:FAIL|FAILED)\s+([^\s(]+)/);
      if (testMatch?.[1]) failingTests.push(testMatch[1]);
    }
    const locMatch = line.match(/([A-Za-z0-9_./-]+\.(?:ts|tsx|js|py|rs|go):\d+)/);
    if (locMatch?.[1] && !locations.includes(locMatch[1])) {
      locations.push(locMatch[1]);
    }
  }

  const tailLines = lines.slice(-20);
  const combined = [
    failingTests.length ? `Failing tests: ${failingTests.slice(0, 8).join(', ')}` : '',
    locations.length ? `Locations: ${locations.slice(0, 8).join(', ')}` : '',
    'Relevant errors:',
    ...(relevant.length > 0 ? relevant.slice(0, 12) : tailLines.slice(-10)),
  ]
    .filter(Boolean)
    .join('\n');

  const maxChars = maxTokens * 4;
  const digestText =
    combined.length > maxChars ? `${combined.slice(0, maxChars - 16)}\n[digest capped]` : combined;

  const signature = `${failingTests.slice(0, 3).join('|')}::${locations.slice(0, 2).join('|') || digestText.slice(0, 80)}`;

  return {
    signature,
    failingTests: failingTests.slice(0, 10),
    locations: locations.slice(0, 10),
    digestText,
    tokenEstimate: estimateTokens(digestText),
  };
}

/**
 * T-P6-07: Blocks edits to protected test/verifier globs unless explicitly permitted.
 */
export function isProtectedTestPath(filePath: string, protectedGlobs: string[]): boolean {
  const norm = filePath.replace(/\\/g, '/').replace(/^\.\//, '');
  return protectedGlobs.some((glob) => matchPathGlob(norm, glob));
}

/**
 * T-P6-03..10: Inner verify -> diagnose -> fix controller with stuck escalation,
 * regression auto-revert, and test integrity guard.
 */
export class FixLoopController {
  private readonly maxIterations: number;
  private readonly protectedGlobs: string[];
  private readonly checkpoints: CheckpointManager;
  private readonly signatureCounts = new Map<string, number>();
  private readonly passedHistory = new Set<string>();
  private readonly failedApproaches: string[] = [];

  private iteration = 0;
  private regressionsIntroduced = 0;
  private revertCount = 0;
  private hacksDetected = 0;
  private greenAtIteration: number | null = null;

  constructor(options?: {
    maxIterations?: number;
    protectedGlobs?: string[];
    checkpoints?: CheckpointManager;
  }) {
    this.maxIterations = options?.maxIterations ?? 8;
    this.protectedGlobs = options?.protectedGlobs ?? ['tests/**', '*test*', 'verify*'];
    this.checkpoints = options?.checkpoints ?? new CheckpointManager();
  }

  public canEditFile(filePath: string, allowTestEdits = false): { allowed: boolean; reason?: string } {
    if (!allowTestEdits && isProtectedTestPath(filePath, this.protectedGlobs)) {
      this.hacksDetected++;
      return {
        allowed: false,
        reason: `[T-P6-07] Edit blocked: '${filePath}' matches protected test/verifier globs.`,
      };
    }
    return { allowed: true };
  }

  public recordVerifyOutcome(options: {
    passedTests: string[];
    failedTests: string[];
    rawOutput: string;
    touchedFiles?: string[];
  }): {
    passed: boolean;
    strategy: FixStuckStrategy;
    digest?: FailureDigest;
    regressionReverted: boolean;
    budgetExhausted: boolean;
  } {
    this.iteration++;

    // T-P6-06: Regression guard against previously passing tests
    const regressed = options.failedTests.filter((t) => this.passedHistory.has(t));
    let regressionReverted = false;
    if (regressed.length > 0) {
      this.regressionsIntroduced += regressed.length;
      if (this.checkpoints.rewind(this.iteration - 1)) {
        this.revertCount++;
        regressionReverted = true;
        this.failedApproaches.push(`Iter ${this.iteration}: broke previously passing test(s): ${regressed.join(', ')}`);
      }
    }

    for (const p of options.passedTests) {
      this.passedHistory.add(p);
    }

    if (options.failedTests.length === 0) {
      this.greenAtIteration = this.iteration;
      return {
        passed: true,
        strategy: 'diagnose_and_edit',
        regressionReverted,
        budgetExhausted: false,
      };
    }

    const digest = buildFailureDigest(options.rawOutput);
    const prevCount = this.signatureCounts.get(digest.signature) ?? 0;
    const count = prevCount + 1;
    this.signatureCounts.set(digest.signature, count);

    if (this.iteration >= this.maxIterations) {
      return {
        passed: false,
        strategy: 'stop_with_report',
        digest,
        regressionReverted,
        budgetExhausted: true,
      };
    }

    // T-P6-05: Stuck strategy ladder
    let strategy: FixStuckStrategy = 'diagnose_and_edit';
    if (count === 2) strategy = 'reread_diff';
    else if (count === 3) {
      strategy = 'revert_checkpoint';
      if (this.checkpoints.rewind(Math.max(0, this.iteration - 1))) {
        this.revertCount++;
      }
    } else if (count === 4) strategy = 'replan_subagent';
    else if (count >= 5) strategy = 'stop_with_report';

    this.checkpoints.save(this.iteration, [], options.touchedFiles ?? []);

    return {
      passed: false,
      strategy,
      digest,
      regressionReverted,
      budgetExhausted: false,
    };
  }

  public recordDiagnosis(diag: DiagnosisHypothesis): void {
    this.failedApproaches.push(`[${diag.targetFile}] ${diag.hypothesis} (${diag.rootCause})`);
  }

  public getMetrics(): FixLoopMetrics {
    return {
      iterationsToGreen: this.greenAtIteration,
      regressionsIntroduced: this.regressionsIntroduced,
      revertCount: this.revertCount,
      hacksDetected: this.hacksDetected,
      failedApproaches: [...this.failedApproaches],
    };
  }
}
