import { describe, it, expect, afterEach } from 'vitest';
import { PrivacyBlocked } from '@fam/shared';
import {
  BLOCKED_LLM_HOSTS,
  installLocalOnlyNetworkGuard,
  uninstallLocalOnlyNetworkGuard,
  isLocalOnlyNetworkGuardActive,
  assertLocalOnlyMode,
  isBlockedLlmHost,
} from '../privacy/local-only-guard.js';

describe('H1 Local-Only Network Guard', () => {
  afterEach(() => {
    uninstallLocalOnlyNetworkGuard();
  });

  it('blocks outbound fetch to all known cloud LLM API hosts when active', async () => {
    installLocalOnlyNetworkGuard();
    expect(isLocalOnlyNetworkGuardActive()).toBe(true);

    for (const host of BLOCKED_LLM_HOSTS) {
      await expect(fetch(`https://${host}/v1/chat/completions`)).rejects.toThrow(PrivacyBlocked);
    }
  });

  it('allows local Ollama endpoints when active', () => {
    installLocalOnlyNetworkGuard();
    expect(isBlockedLlmHost('http://127.0.0.1:11434/api/chat')).toBe(false);
    expect(isBlockedLlmHost('http://localhost:11434/api/tags')).toBe(false);
  });

  it('throws when localOnly is false in eval/improve contexts', () => {
    expect(() => assertLocalOnlyMode(false, 'eval')).toThrow(PrivacyBlocked);
    expect(() => assertLocalOnlyMode(true, 'eval')).not.toThrow();
  });
});
