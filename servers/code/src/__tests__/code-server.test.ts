import { describe, it, expect } from 'vitest';
import { parseDiagnostics, parseTestOutput, capOutput } from '../runners.js';

describe('@fam/code contract tests', () => {
  it('parses TypeScript and Rust diagnostics into structured items', () => {
    const diags = parseDiagnostics(
      'src/app.ts(12,5): error TS2322: Type string is not assignable\nsrc/main.rs:44:10: error[E0308]: mismatched types',
    );
    expect(diags).toHaveLength(2);
    expect(diags[0]).toEqual({ file: 'src/app.ts', line: 12, message: 'TS2322: Type string is not assignable' });
    expect(diags[1]).toEqual({ file: 'src/main.rs', line: 44, message: 'error[E0308]: mismatched types' });
  });

  it('parses pytest and vitest outputs into structured test results', () => {
    const py = parseTestOutput('pytest', 'FAILED tests/test_math.py::test_mul - assert 5 == 6\n1 failed, 3 passed in 0.12s', '', 1);
    expect(py.passed).toBe(3);
    expect(py.failedCount).toBe(1);
    expect(py.failed[0]?.name).toBe('test_mul');

    const vit = parseTestOutput('vitest', 'Tests  5 passed (5)', '', 0);
    expect(vit.passed).toBe(5);
    expect(vit.failedCount).toBe(0);
  });

  it('caps large output with truncation indicator', () => {
    const capped = capOutput('a'.repeat(9000), 8000);
    expect(capped).toContain('[truncated');
  });
});
