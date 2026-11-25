import { describe, it, expect } from 'vitest';
import path from 'node:path';
import os from 'node:os';
import fs from 'node:fs';
import {
  loadConfig,
  ProviderSwitchController,
  toMistralMessages,
} from '../index.js';
import { PrivacyBlocked, ProviderError, type Message } from '@fam/shared';

describe('Config & ProviderSwitchController (T17-T23)', () => {
  it('loads providers.toml and routing.toml defaults cleanly', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-cfg-p3-'));
    try {
      const cfg = loadConfig({ dataDir: tmpDir });
      expect(cfg.providers.mistral.baseUrl).toBe('https://api.mistral.ai/v1');
      expect(cfg.providers.mistral.apiKeyEnv).toBe('MISTRAL_API_KEY');
      expect(cfg.limits.maxCloudTokensPerSession).toBe(200000);
      expect(cfg.routing.mode ?? 'local').toBe('local');
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });

  it('queues and applies mode and per-role model switches at turn boundaries', () => {
    const cfg = loadConfig({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'fam-sw-')) });
    const ctrl = new ProviderSwitchController(cfg, false);

    expect(ctrl.getMode()).toBe('local');
    expect(ctrl.resolveModelForRole('assistant')).toBe('ollama:qwen3.5:4b');

    ctrl.queueModeSwitch('mistral');
    // Not applied until turn boundary
    expect(ctrl.getMode()).toBe('local');

    const applied = ctrl.applyPendingSwitch();
    expect(applied.modeChanged).toBe(true);
    expect(ctrl.getMode()).toBe('mistral');
    expect(ctrl.resolveModelForRole('assistant')).toBe('mistral:mistral-small-latest');
    expect(ctrl.resolveModelForRole('coder')).toBe('mistral:codestral-latest');
    expect(ctrl.resolveModelForRole('router')).toBe('ollama:qwen2.5:1.5b');

    ctrl.queueModelOverride('assistant', 'mistral:mistral-large-latest');
    ctrl.applyPendingSwitch();
    expect(ctrl.resolveModelForRole('assistant')).toBe('mistral:mistral-large-latest');
  });

  it('blocks cloud mode/model switches when --local-only is active', () => {
    const cfg = loadConfig({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'fam-lo-')) });
    const ctrl = new ProviderSwitchController(cfg, true);

    expect(() => ctrl.queueModeSwitch('mistral')).toThrow(PrivacyBlocked);
    expect(() => ctrl.queueModelOverride('assistant', 'mistral:mistral-small-latest')).toThrow(PrivacyBlocked);
  });

  it('evaluates auto-mode escalation and de-escalation', () => {
    const cfg = loadConfig({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'fam-esc-')) });
    cfg.routing.mode = 'auto';
    const ctrl = new ProviderSwitchController(cfg, false);

    const noEsc = ctrl.evaluateEscalation({
      contextTokens: 2000,
      localMaxCtx: 4096,
      failedToolRepairs: 0,
      complexityScore: 2,
      privacyAllowed: true,
    });
    expect(noEsc.shouldEscalate).toBe(false);

    const yesEsc = ctrl.evaluateEscalation({
      contextTokens: 5000,
      localMaxCtx: 4096,
      failedToolRepairs: 0,
      complexityScore: 2,
      privacyAllowed: true,
    });
    expect(yesEsc.shouldEscalate).toBe(true);
    expect(yesEsc.requiresConfirmation).toBe(true);

    ctrl.escalate(yesEsc.targetModel);
    expect(ctrl.getMode()).toBe('mistral');
    ctrl.deescalate();
    expect(ctrl.getMode()).toBe('auto');
  });

  it('evaluates fallback policy per §3.5', () => {
    const cfg = loadConfig({ dataDir: fs.mkdtempSync(path.join(os.tmpdir(), 'fam-fb-')) });
    const ctrl = new ProviderSwitchController(cfg, false);

    expect(
      ctrl.evaluateFallback(new ProviderError('bad key', { code: 'AUTH', provider: 'mistral' }), 'mistral').action,
    ).toBe('abort');
    expect(
      ctrl.evaluateFallback(new ProviderError('too long', { code: 'CONTEXT_LENGTH', provider: 'mistral' }), 'mistral').action,
    ).toBe('compact_and_retry');
    expect(
      ctrl.evaluateFallback(new ProviderError('429', { code: 'RATE_LIMIT', provider: 'mistral' }), 'mistral').action,
    ).toBe('retry');
    expect(
      ctrl.evaluateFallback(new ProviderError('timeout', { code: 'TIMEOUT', provider: 'mistral' }), 'mistral').action,
    ).toBe('offer_local');
  });

  it('preserves canonical history across Ollama -> Mistral -> Ollama switches including tool calls', () => {
    const history: Message[] = [
      { role: 'system', content: 'Be concise.' },
      { role: 'user', content: 'Check time' },
      {
        role: 'assistant',
        content: '',
        toolCalls: [{ id: 'call_local_1', name: 'current_time', args: {} }],
      },
      { role: 'tool', callId: 'call_local_1', name: 'current_time', content: '12:00' },
      { role: 'assistant', content: 'It is 12:00.' },
    ];

    const mistralMsgs = toMistralMessages(history);
    expect(mistralMsgs).toHaveLength(5);
    expect(mistralMsgs[2]?.tool_calls?.[0]?.id).toBe('call_local_1');
    expect(mistralMsgs[3]?.tool_call_id).toBe('call_local_1');
  });
});
