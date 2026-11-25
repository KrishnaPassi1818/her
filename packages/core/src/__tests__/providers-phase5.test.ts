import { describe, it, expect, beforeAll, afterAll } from 'vitest';
import {
  CloudBudgetTracker,
  MistralProviderAdapter,
  PrivacyGate,
  resolveApiKey,
} from '../index.js';
import { BudgetExceeded, PrivacyBlocked, redactSecrets } from '@fam/shared';
import { startMockMistralServer, type MockMistralServerHandle } from './mocks/mock-mistral-server.js';

describe('Phase 5: Privacy, Redaction, Budgets & Keyring (T29-T33)', () => {
  let mock: MockMistralServerHandle;

  beforeAll(async () => {
    mock = await startMockMistralServer('streaming');
  });

  afterAll(async () => {
    await mock.close();
  });

  it('never sends tainted or secret content to Mistral mock server', async () => {
    const gate = new PrivacyGate();
    gate.taint('Read .env file');

    const adapter = new MistralProviderAdapter({
      baseUrl: mock.url,
      apiKey: 'mistral_secret_key_xyz_999',
      privacyGate: gate,
    });

    const beforeCount = mock.requestCount;
    await expect(async () => {
      for await (const _ of adapter.chat({
        model: 'mistral-small-latest',
        messages: [{ role: 'user', content: 'Summarize the env file' }],
      })) {
        // noop
      }
    }).rejects.toThrow(PrivacyBlocked);

    expect(mock.requestCount).toBe(beforeCount);
  });

  it('redacts Bearer tokens and API key assignments in logger', () => {
    const out = redactSecrets('Authorization: Bearer my_mistral_secret_token_123456 MISTRAL_API_KEY=abc123');
    expect(out).not.toContain('my_mistral_secret_token_123456');
    expect(out).not.toContain('abc123');
  });

  it('enforces CloudBudgetTracker token cap, warning threshold, RPM, and cost', () => {
    const tracker = new CloudBudgetTracker(
      { maxCloudTokensPerSession: 1000, maxCloudRequestsPerMinute: 2, warnAtPercent: 80 },
      { 'mistral:mistral-small-latest': { inputPerMtok: 1.0, outputPerMtok: 3.0 } },
    );

    tracker.checkBeforeRequest(10_000);
    const r1 = tracker.recordUsage('mistral:mistral-small-latest', {
      promptTokens: 500,
      completionTokens: 350,
    });
    expect(r1.warning).toContain('85%');
    expect(tracker.getSnapshot(10_000).estimatedCostUsd).toBeCloseTo(0.00155, 5);

    tracker.checkBeforeRequest(10_100);
    // 3rd request within 60s hits RPM cap
    expect(() => tracker.checkBeforeRequest(10_200)).toThrow(BudgetExceeded);

    // Token cap
    tracker.recordUsage('mistral:mistral-small-latest', { promptTokens: 200, completionTokens: 0 });
    expect(() => tracker.checkBeforeRequest(80_000)).toThrow(BudgetExceeded);
  });

  it('resolves API key from env safely', () => {
    process.env['FAM_TEST_KEY_PHASE5'] = 'test_val_123';
    expect(resolveApiKey('FAM_TEST_KEY_PHASE5')).toBe('test_val_123');
    delete process.env['FAM_TEST_KEY_PHASE5'];
    expect(resolveApiKey('FAM_TEST_KEY_PHASE5')).toBe('');
  });
});
