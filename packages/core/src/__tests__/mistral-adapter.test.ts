import { describe, it, expect, beforeAll, afterAll } from 'vitest';
import {
  MistralProviderAdapter,
  ProviderModelAdapter,
  toMistralMessages,
  validateMistralTools,
  parseMistralToolArgs,
  redactMistralSecrets,
} from '../providers/index.js';
import { ProviderError, PrivacyBlocked, type ToolDescriptor } from '@fam/shared';
import { PrivacyGate } from '../privacy/index.js';
import { startMockMistralServer, type MockMistralServerHandle } from './mocks/mock-mistral-server.js';

const SAMPLE_TOOLS: ToolDescriptor[] = [
  {
    name: 'fs.read_file',
    alias: 'fs_read_file',
    category: 'filesystem',
    timeoutMs: 30000,
    description: 'Read a file',
    inputSchema: { type: 'object', properties: { path: { type: 'string' } }, required: ['path'] },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    tier: 0,
  },
  {
    name: 'builtin.echo',
    alias: 'echo',
    category: 'general',
    timeoutMs: 30000,
    description: 'Echo text',
    inputSchema: { type: 'object', properties: { text: { type: 'string' } }, required: ['text'] },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false },
    tier: 0,
  },
];

describe('Mistral Mapper & Validators (T10-T14)', () => {
  it('normalizes tool_call_ids and orphaned tool messages', () => {
    const msgs = toMistralMessages(
      [
        { role: 'user', content: 'hi' },
        {
          role: 'assistant',
          content: '',
          toolCalls: [{ id: 'call:weird/1', name: 'echo', args: { text: 'a' } }],
        },
        { role: 'tool', callId: 'call:weird/1', name: 'echo', content: 'a' },
        { role: 'tool', callId: 'orphan_99', name: 'echo', content: 'stale' },
      ],
      'You are helpful.',
    );

    expect(msgs[0]).toEqual({ role: 'system', content: 'You are helpful.' });
    expect(msgs[2]?.tool_calls?.[0]?.id).toBe('callweird1');
    expect(msgs[3]).toEqual({
      role: 'tool',
      tool_call_id: 'callweird1',
      name: 'echo',
      content: 'a',
    });
    expect(msgs[4]?.role).toBe('user');
    expect(String(msgs[4]?.content)).toContain('orphan_99');
  });

  it('detects tool name collisions after aliasing', () => {
    const colliding: ToolDescriptor[] = [
      { ...SAMPLE_TOOLS[0]!, name: 'a.read', alias: 'read_file' },
      { ...SAMPLE_TOOLS[0]!, name: 'b.read', alias: 'read_file' },
    ];
    expect(() => validateMistralTools(colliding)).toThrow(/collision/i);
  });

  it('repairs malformed JSON tool arguments', () => {
    expect(parseMistralToolArgs('```json\n{"x": 1,}\n```')).toEqual({ x: 1 });
    expect(parseMistralToolArgs('not json')).toEqual({ raw: 'not json' });
    expect(parseMistralToolArgs('')).toEqual({});
  });

  it('redacts API keys from error text', () => {
    const redacted = redactMistralSecrets('Authorization: Bearer super_secret_mistral_key_12345', 'super_secret_mistral_key_12345');
    expect(redacted).not.toContain('super_secret_mistral_key_12345');
  });
});

describe('MistralProviderAdapter Contract Tests (T08-T16)', () => {
  let mock: MockMistralServerHandle;

  beforeAll(async () => {
    mock = await startMockMistralServer('streaming');
  });

  afterAll(async () => {
    await mock.close();
  });

  const makeAdapter = (privacyGate?: PrivacyGate) =>
    new MistralProviderAdapter({
      baseUrl: mock.url,
      apiKey: 'test_mistral_key_abcdef',
      maxRetries: 2,
      privacyGate,
    });

  it('lists models and checks health', async () => {
    mock.setScenario('streaming');
    const adapter = makeAdapter();
    const models = await adapter.listModels();
    expect(models.map((m) => m.id)).toContain('mistral:mistral-small-latest');
    const health = await adapter.health('mistral-small-latest');
    expect(health.ok).toBe(true);
    expect(health.authenticated).toBe(true);
    expect(health.rateLimit?.limitRequests).toBe(60);
  });

  it('streams plain chat and usage', async () => {
    mock.setScenario('streaming');
    const model = new ProviderModelAdapter(makeAdapter(), 'mistral-small-latest');
    let text = '';
    let totalTokens = 0;
    for await (const chunk of model.chat({ messages: [{ role: 'user', content: 'hello' }] })) {
      text += chunk.delta;
      if (chunk.usage?.totalTokens) totalTokens = chunk.usage.totalTokens;
    }
    expect(text).toBe('Hello Mistral!');
    expect(totalTokens).toBe(14);
  });

  it('assembles incremental single tool call and parallel tool calls', async () => {
    mock.setScenario('single_tool');
    const adapter = makeAdapter();
    const calls = [];
    for await (const chunk of adapter.chat({
      model: 'mistral-small-latest',
      messages: [{ role: 'user', content: 'read readme' }],
      tools: SAMPLE_TOOLS,
    })) {
      if (chunk.toolCalls) calls.push(...chunk.toolCalls);
    }
    expect(calls).toEqual([{ id: 'call_abc123', name: 'fs_read_file', args: { path: 'README.md' } }]);

    mock.setScenario('parallel_tools');
    const parallelCalls = [];
    for await (const chunk of adapter.chat({
      model: 'mistral-large-latest',
      messages: [{ role: 'user', content: 'run both' }],
      tools: SAMPLE_TOOLS,
    })) {
      if (chunk.toolCalls) parallelCalls.push(...chunk.toolCalls);
    }
    expect(parallelCalls).toHaveLength(2);
    expect(parallelCalls[0]?.name).toBe('echo');
    expect(parallelCalls[1]?.name).toBe('current_time');
  });

  it('sends response_format for jsonSchema requests', async () => {
    mock.setScenario('json_schema');
    const adapter = makeAdapter();
    let text = '';
    for await (const chunk of adapter.chat({
      model: 'mistral-small-latest',
      messages: [{ role: 'user', content: 'json' }],
      jsonSchema: { type: 'object', properties: { ok: { type: 'boolean' } } },
    })) {
      text += chunk.delta;
    }
    expect(JSON.parse(text)).toEqual({ ok: true, count: 3 });
    expect(mock.lastRequestBody?.['response_format']).toBeDefined();
  });

  it('retries 429 and 500, and fails fast on 401 and context_length 400', async () => {
    const adapter = makeAdapter();

    mock.setScenario('rate_limit_once');
    let text = '';
    for await (const c of adapter.chat({ model: 'mistral-small-latest', messages: [{ role: 'user', content: 'hi' }] })) {
      text += c.delta;
    }
    expect(text).toBe('Hello Mistral!');

    mock.setScenario('server_500_once');
    text = '';
    for await (const c of adapter.chat({ model: 'mistral-small-latest', messages: [{ role: 'user', content: 'hi' }] })) {
      text += c.delta;
    }
    expect(text).toBe('Hello Mistral!');

    mock.setScenario('auth_401');
    await expect(async () => {
      for await (const _ of adapter.chat({ model: 'mistral-small-latest', messages: [{ role: 'user', content: 'hi' }] })) {
        // noop
      }
    }).rejects.toThrow(ProviderError);

    mock.setScenario('context_length_400');
    try {
      for await (const _ of adapter.chat({ model: 'mistral-small-latest', messages: [{ role: 'user', content: 'hi' }] })) {
        // noop
      }
      expect.unreachable('should have thrown');
    } catch (err) {
      expect(err).toBeInstanceOf(ProviderError);
      expect((err as ProviderError).providerCode).toBe('CONTEXT_LENGTH');
    }
  });

  it('enforces PrivacyGate before sending to Mistral', async () => {
    mock.setScenario('streaming');
    const gate = new PrivacyGate({
      localOnlyPaths: ['**/.env*'],
      secretRegexes: ['AIza[0-9A-Za-z\\-_]{35}'],
      failClosed: true,
    });
    const adapter = makeAdapter(gate);

    await expect(async () => {
      for await (const _ of adapter.chat({
        model: 'mistral-small-latest',
        messages: [{ role: 'user', content: 'Here is AIzaSyD123456789012345678901234567890123' }],
      })) {
        // noop
      }
    }).rejects.toThrow(PrivacyBlocked);
  });
});
