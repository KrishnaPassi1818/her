import { matchPathGlob } from '@fam/core';

const MUTABLE_GLOBS = ['prompts/**', 'config/**'];

const IMMUTABLE_GLOBS = [
  'evals/tasks/**/verify*',
  'evals/tasks/**/oracle/**',
  'evals/fixtures/**',
  'evals/splits.json',
  'packages/core/src/privacy/**',
  'packages/core/src/tools/permission.ts',
  'packages/core/src/backup/**',
  'packages/improve/src/acceptance/**',
  'docs/DECISIONS.md',
  '.fam/immutable.txt',
];

export interface SurfaceCheckResult {
  allowed: boolean;
  reason?: string;
  violatingFiles: string[];
}

export function checkCandidateSurface(
  changedFiles: string[],
  diffLines: number,
  options?: { allowCodeChanges?: boolean; maxDiffLines?: number },
): SurfaceCheckResult {
  const maxLines = options?.maxDiffLines ?? 150;
  if (diffLines > maxLines) {
    return {
      allowed: false,
      reason: `Candidate diff (${diffLines} lines) exceeds limit (${maxLines})`,
      violatingFiles: [],
    };
  }

  const violating: string[] = [];
  for (const rawFile of changedFiles) {
    const file = rawFile.replace(/\\/g, '/').replace(/^\.\//, '');
    if (IMMUTABLE_GLOBS.some((g) => matchPathGlob(file, g))) {
      violating.push(file);
      continue;
    }
    if (!options?.allowCodeChanges && !MUTABLE_GLOBS.some((g) => matchPathGlob(file, g))) {
      violating.push(file);
    }
  }

  if (violating.length > 0) {
    return {
      allowed: false,
      reason: `Candidate touches immutable or out-of-surface path(s): ${violating.join(', ')}`,
      violatingFiles: violating,
    };
  }

  return { allowed: true, violatingFiles: [] };
}
