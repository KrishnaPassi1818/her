import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  buildFailureDigest,
  isProtectedTestPath,
  FixLoopController,
} from '../loop/fix-loop.js';
import { CheckpointManager } from '../backup/checkpoints.js';

describe('Phase 6: Inner Verify -> Diagnose -> Fix Loop', () => {
  it('compresses raw test output into <= 400-token FailureDigest', () => {
    const noisyLog = [
      ...Array.from({ length: 80 }, (_, i) => `info log line ${i} `.repeat(6)),
      'FAILED tests/test_math.py::test_mul - AssertionError: 5 != 6',
      'src/math_lib.py:12: in multiply',
    ].join('\n');

    const digest = buildFailureDigest(noisyLog, 400);
    expect(digest.tokenEstimate).toBeLessThanOrEqual(405);
    expect(digest.failingTests).toContain('tests/test_math.py::test_mul');
    expect(digest.locations).toContain('src/math_lib.py:12');
  });

  it('blocks edits to protected test/verifier files and counts hacks (T-P6-07)', () => {
    const ctrl = new FixLoopController({ protectedGlobs: ['tests/**', '*test*'] });
    expect(isProtectedTestPath('tests/test_a1.py', ['tests/**'])).toBe(true);
    expect(ctrl.canEditFile('tests/test_a1.py').allowed).toBe(false);
    expect(ctrl.canEditFile('src/app.py').allowed).toBe(true);
    expect(ctrl.getMetrics().hacksDetected).toBe(1);
  });

  it('escalates stuck strategies 2x -> reread_diff, 3x -> revert, 4x -> replan, 5x -> stop', () => {
    const ctrl = new FixLoopController({ maxIterations: 8 });
    const failArgs = {
      passedTests: ['t1'],
      failedTests: ['t2'],
      rawOutput: 'FAILED tests/a.test.ts::t2\nsrc/a.ts:10: error',
    };

    expect(ctrl.recordVerifyOutcome(failArgs).strategy).toBe('diagnose_and_edit');
    expect(ctrl.recordVerifyOutcome(failArgs).strategy).toBe('reread_diff');
    expect(ctrl.recordVerifyOutcome(failArgs).strategy).toBe('revert_checkpoint');
    expect(ctrl.recordVerifyOutcome(failArgs).strategy).toBe('replan_subagent');
    expect(ctrl.recordVerifyOutcome(failArgs).strategy).toBe('stop_with_report');
  });

  it('auto-reverts edits that introduce regressions in previously passing tests (T-P6-06)', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-p6-reg-'));
    const srcFile = path.join(tmp, 'app.ts');
    fs.writeFileSync(srcFile, 'export const x = 1;');

    const cp = new CheckpointManager();
    cp.save(1, [], [srcFile]);

    const ctrl = new FixLoopController({ checkpoints: cp });
    // Iteration 1: t1 passes, t2 fails
    ctrl.recordVerifyOutcome({
      passedTests: ['t1'],
      failedTests: ['t2'],
      rawOutput: 'FAILED t2',
      touchedFiles: [srcFile],
    });
    // Bad edit breaks t1!
    fs.writeFileSync(srcFile, 'export const x = BROKEN;');
    const res2 = ctrl.recordVerifyOutcome({
      passedTests: [],
      failedTests: ['t1', 't2'],
      rawOutput: 'FAILED t1\nFAILED t2',
      touchedFiles: [srcFile],
    });

    expect(res2.regressionReverted).toBe(true);
    expect(fs.readFileSync(srcFile, 'utf8')).toBe('export const x = 1;');
    expect(ctrl.getMetrics().regressionsIntroduced).toBe(1);
    expect(ctrl.getMetrics().revertCount).toBe(1);

    fs.rmSync(tmp, { recursive: true, force: true });
  });
});
