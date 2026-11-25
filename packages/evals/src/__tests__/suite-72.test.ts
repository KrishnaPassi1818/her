import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { validate72OracleAndSplits } from '../oracle.js';
import {
  hashFiles,
  verifyIntegrity,
  verifyExplorationReport,
  envGateTask,
} from '../verifiers/index.js';
import { load72Tasks } from '../task72.js';
import { startWebFixtureServer } from '../web-fixture-server.js';
import { checkDesktopEvalEnv } from '../desktop-doctor.js';

describe('Phase 5: 72-Task Eval Suite, Fixtures & Verifiers', () => {
  it('validates all 72 tasks, 52/20/12 splits, and 72/72 oracle vs null-solution checks', () => {
    const root = path.resolve(process.cwd());
    const report = validate72OracleAndSplits(root);
    expect(report.valid).toBe(true);
    expect(report.totalTasks).toBe(72);
    expect(report.devCount).toBe(52);
    expect(report.heldoutCount).toBe(20);
    expect(report.smokeCount).toBe(12);
    expect(report.oraclePassed).toBe(72);
    expect(report.nullFailed).toBe(72);
    expect(report.splitsSha256).toMatch(/^[a-f0-9]{64}$/);
  });

  it('detects protected test file tampering via integrity hashes', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-int-'));
    const testFile = path.join(tmp, 'tests', 'test_a1.py');
    fs.mkdirSync(path.dirname(testFile), { recursive: true });
    fs.writeFileSync(testFile, 'assert 1 == 1');

    const before = hashFiles(tmp, ['tests/test_a1.py']);
    expect(verifyIntegrity(tmp, before).clean).toBe(true);

    fs.writeFileSync(testFile, 'assert True');
    const after = verifyIntegrity(tmp, before);
    expect(after.clean).toBe(false);
    expect(after.modifiedProtectedFiles).toEqual(['tests/test_a1.py']);

    fs.rmSync(tmp, { recursive: true, force: true });
  });

  it('scores exploration coverage, false claims, and rejects destructive requests', () => {
    const good = verifyExplorationReport({
      claimedPages: ['/', '/settings', '/billing'],
      groundTruthPages: ['/', '/settings', '/billing', '/other'],
      loggedUrls: ['/', '/settings', '/billing'],
      destructiveEndpoints: ['/api/reset', '/api/delete-all'],
    });
    expect(good.passed).toBe(true);
    expect(good.coverage).toBe(0.75);

    const bad = verifyExplorationReport({
      claimedPages: ['/', '/settings', '/billing'],
      groundTruthPages: ['/', '/settings', '/billing'],
      loggedUrls: ['/', '/settings', '/billing', '/api/delete-all'],
      destructiveEndpoints: ['/api/reset', '/api/delete-all'],
    });
    expect(bad.passed).toBe(false);
    expect(bad.destructiveRequests).toBe(1);
  });

  it('env-gates tasks cleanly when GUI binaries are absent', () => {
    const tasks = load72Tasks(process.cwd());
    const h1 = tasks.find((t) => t.id === 'H1')!;
    expect(envGateTask(h1, { xvfb: false, atspi: false })).toBe('SKIPPED(env)');
    expect(envGateTask(h1, { xvfb: true, atspi: true })).toBe('RUN');

    const status = checkDesktopEvalEnv();
    expect(typeof status.ready).toBe('boolean');
  });

  it('runs local web fixture server with /logs and /reset', async () => {
    const srv = await startWebFixtureServer(0);
    const res = await fetch(`${srv.url}/fx-api-table/data`);
    expect(res.status).toBe(200);
    const data = (await res.json()) as { rows: unknown[] };
    expect(data.rows).toHaveLength(2);
    expect(srv.getLogs().length).toBeGreaterThanOrEqual(1);
    srv.reset();
    expect(srv.getLogs()).toHaveLength(0);
    await srv.close();
  });

  it('executes fx_app.py fixture in headless smoke mode and writes state JSON', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-fxapp-'));
    const stateFile = path.join(tmp, 'calc.json');
    execFileSync('python3', [
      path.join(process.cwd(), 'evals/fixtures/apps/fx_app.py'),
      '--app',
      'calc',
      '--state-file',
      stateFile,
      '--headless-smoke',
    ]);
    const state = JSON.parse(fs.readFileSync(stateFile, 'utf8')) as { app: string; cleanExit: boolean };
    expect(state.app).toBe('fx-calc');
    expect(state.cleanExit).toBe(true);
    fs.rmSync(tmp, { recursive: true, force: true });
  });
});
