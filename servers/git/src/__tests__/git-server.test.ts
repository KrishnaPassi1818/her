import { describe, it, expect } from 'vitest';
import { assertLocalGitSafe } from '../server.js';

describe('@fam/git contract tests', () => {
  it('blocks remote git operations per D5', () => {
    for (const op of ['push', 'fetch', 'pull', 'remote', 'clone']) {
      expect(() => assertLocalGitSafe(op)).toThrow(/disabled by policy/);
    }
    expect(() => assertLocalGitSafe('status')).not.toThrow();
    expect(() => assertLocalGitSafe('commit')).not.toThrow();
  });
});
