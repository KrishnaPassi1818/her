import { execFile } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const MAX_OUTPUT_BYTES = 8000;

export interface DiagnosticItem {
  file: string;
  line: number;
  message: string;
}

export interface FailedTestItem {
  name: string;
  file?: string;
  line?: number;
  message: string;
  stack_head?: string;
}

export interface StructuredTestResult {
  runner: 'vitest' | 'pytest' | 'cargo' | 'go' | 'unknown';
  passed: number;
  failedCount: number;
  failed: FailedTestItem[];
  summary: string;
}

export function capOutput(text: string, limit = MAX_OUTPUT_BYTES): string {
  if (Buffer.byteLength(text, 'utf8') <= limit) return text;
  const sliced = text.slice(0, limit);
  const dropped = Buffer.byteLength(text, 'utf8') - Buffer.byteLength(sliced, 'utf8');
  return `${sliced}\n[truncated ${dropped} bytes — narrow selector or path]`;
}

export function detectProjectRunner(cwd: string): 'vitest' | 'pytest' | 'cargo' | 'go' | 'unknown' {
  if (fs.existsSync(path.join(cwd, 'Cargo.toml'))) return 'cargo';
  if (fs.existsSync(path.join(cwd, 'go.mod'))) return 'go';
  if (fs.existsSync(path.join(cwd, 'pytest.ini')) || fs.existsSync(path.join(cwd, 'pyproject.toml'))) return 'pytest';
  if (fs.existsSync(path.join(cwd, 'package.json'))) return 'vitest';
  const files = fs.readdirSync(cwd);
  if (files.some((f) => f.endsWith('.py'))) return 'pytest';
  return 'unknown';
}

export async function runExec(
  cmd: string,
  args: string[],
  cwd: string,
  timeoutMs = 120000,
): Promise<{ stdout: string; stderr: string; exitCode: number }> {
  try {
    const res = await execFileAsync(cmd, args, {
      cwd,
      timeout: timeoutMs,
      maxBuffer: 4 * 1024 * 1024,
    });
    return { stdout: res.stdout, stderr: res.stderr, exitCode: 0 };
  } catch (err: unknown) {
    const e = err as { stdout?: string; stderr?: string; code?: number; message?: string };
    return {
      stdout: e.stdout ?? '',
      stderr: e.stderr ?? e.message ?? '',
      exitCode: typeof e.code === 'number' ? e.code : 1,
    };
  }
}

export function parseDiagnostics(output: string): DiagnosticItem[] {
  const items: DiagnosticItem[] = [];
  for (const line of output.split('\n')) {
    const tsMatch = line.match(/^([^\s(:]+)\((\d+),\d+\):\s*(error|warning)\s*(.+)$/);
    if (tsMatch) {
      items.push({ file: tsMatch[1]!, line: Number(tsMatch[2]), message: tsMatch[4]!.trim() });
      continue;
    }
    const colonMatch = line.match(/^([^\s:]+):(\d+)(?::\d+)?:\s*(.+)$/);
    if (colonMatch) {
      items.push({ file: colonMatch[1]!, line: Number(colonMatch[2]), message: colonMatch[3]!.trim() });
    }
    if (items.length >= 50) break;
  }
  return items;
}

export function parseTestOutput(
  runner: StructuredTestResult['runner'],
  stdout: string,
  stderr: string,
  exitCode: number,
): StructuredTestResult {
  const combined = `${stdout}\n${stderr}`.trim();
  const failed: FailedTestItem[] = [];
  let passed = 0;
  let failedCount = 0;

  if (runner === 'pytest') {
    const pMatch = combined.match(/(\d+)\s+passed/);
    const fMatch = combined.match(/(\d+)\s+failed/);
    passed = pMatch ? Number(pMatch[1]) : 0;
    failedCount = fMatch ? Number(fMatch[1]) : exitCode === 0 ? 0 : 1;
    for (const m of combined.matchAll(/^FAILED\s+([^\s:]+)::([^\s-]+)(?:\s*-\s*(.+))?$/gm)) {
      failed.push({ file: m[1], name: m[2]!, message: m[3] || 'Assertion failed' });
    }
  } else if (runner === 'cargo') {
    for (const m of combined.matchAll(/test result: \w+\.\s+(\d+) passed;\s+(\d+) failed/g)) {
      passed += Number(m[1]);
      failedCount += Number(m[2]);
    }
    for (const m of combined.matchAll(/^test\s+(\S+)\s+\.\.\.\s+FAILED$/gm)) {
      failed.push({ name: m[1]!, message: 'Rust test failed' });
    }
  } else {
    const pMatch = combined.match(/(\d+)\s+passed/);
    const fMatch = combined.match(/(\d+)\s+failed/);
    passed = pMatch ? Number(pMatch[1]) : exitCode === 0 ? 1 : 0;
    failedCount = fMatch ? Number(fMatch[1]) : exitCode === 0 ? 0 : 1;
    for (const m of combined.matchAll(/FAIL\s+([^\n]+)/g)) {
      failed.push({ name: m[1]!.trim(), message: 'Test failed' });
    }
  }

  return {
    runner,
    passed,
    failedCount,
    failed: failed.slice(0, 20),
    summary: capOutput(combined.split('\n').slice(-20).join('\n'), 2000),
  };
}
