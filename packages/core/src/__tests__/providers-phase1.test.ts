import { describe, it, expect, vi, beforeEach } from 'vitest';
import {
  parseModelRef,
  formatModelRef,
  isCloudProvider,
  ProviderRegistry,
  OllamaProviderAdapter,
  GeminiProviderAdapter,
  getDefaultModelCapabilities,
} from '../providers/index.js';
import { PrivacyBlocked } from '@fam/shared';

describe('ModelRef (T04)', () => {
  it('parses provider:model splitting on first colon only', () => {
    const ref = parseModelRef('ollama:qwen2.5-coder:7b');
    expect(ref).toEqual({
      provider: 'ollama',
      model: 'qwen2.5-coder:7b',
      raw: 'ollama:qwen2.5-coder:7b',
    });
    expect(formatModelRef(ref)).toBe('ollama:qwen2.5-coder:7b');
    expect(isCloudProvider(ref.provider)).toBe(false);
  });

  it('parses mistral:mistral-small-latest', () => {
    const ref = parseModelRef('mistral:mistral-small-latest');
    expect(ref).toEqual({
      provider: 'mistral',
      model: 'mistral-small-latest',
      raw: 'mistral:mistral-small-latest',
    });
    expect(isCloudProvider(ref.provider)).toBe(true);
  });

  it('defaults bare model names with tags to ollama', () => {
    const ref = parseModelRef('llama3.1:8b');
    expect(ref).toEqual({
      provider: 'ollama',
      model: 'llama3.1:8b',
      raw: 'ollama:llama3.1:8b',
    });
  });

  it('defaults bare gemini-* names to gemini', () => {
    const ref = parseModelRef('gemini-2.5-flash');
    expect(ref).toEqual({
      provider: 'gemini',
      model: 'gemini-2.5-flash',
      raw: 'gemini:gemini-2.5-flash',
    });
    expect(isCloudProvider(ref.provider)).toBe(true);
  });

  it('throws on empty input or missing model after prefix', () => {
    expect(() => parseModelRef('')).toThrow();
    expect(() => parseModelRef('mistral:')).toThrow();
  });
});

describe('ProviderRegistry & Capabilities (T05-T07)', () => {
  let registry: ProviderRegistry;

  beforeEach(() => {
    registry = new ProviderRegistry();
    registry.register(new OllamaProviderAdapter({ host: 'http://127.0.0.1:11434' }));
    registry.register(new GeminiProviderAdapter({ apiKey: 'test-gemini-key' }));
  });

  it('resolves registered providers into ModelAdapter', () => {
    const { adapter, ref, modelAdapter } = registry.resolve('ollama:qwen3.5:4b');
    expect(adapter.id).toBe('ollama');
    expect(adapter.kind).toBe('local');
    expect(ref.model).toBe('qwen3.5:4b');
    expect(modelAdapter.id).toBe('ollama:qwen3.5:4b');
    expect(modelAdapter.caps.maxCtx).toBe(4096);
  });

  it('blocks cloud providers when localOnly is active', () => {
    registry.setLocalOnly(true);
    expect(() => registry.resolve('gemini:gemini-2.5-flash')).toThrow(PrivacyBlocked);
    expect(() => registry.resolve('mistral:mistral-small-latest')).toThrow(PrivacyBlocked);
    // local still works
    expect(registry.resolve('qwen3.5:4b').adapter.id).toBe('ollama');
  });

  it('caches health checks and invalidates on clearHealthCache', async () => {
    const gemini = registry.get('gemini')!;
    const spy = vi.spyOn(gemini, 'health');

    const h1 = await registry.getHealthCached('gemini', 60_000);
    const h2 = await registry.getHealthCached('gemini', 60_000);
    expect(h1.ok).toBe(true);
    expect(h2.ok).toBe(true);
    expect(spy).toHaveBeenCalledTimes(1);

    registry.clearHealthCache('gemini');
    await registry.getHealthCached('gemini', 60_000);
    expect(spy).toHaveBeenCalledTimes(2);
  });

  it('returns expected default capabilities for mistral, gemini, and ollama', () => {
    expect(getDefaultModelCapabilities('mistral', 'mistral-large-latest').contextWindow).toBe(128000);
    expect(getDefaultModelCapabilities('mistral', 'codestral-latest').contextWindow).toBe(256000);
    expect(getDefaultModelCapabilities('gemini', 'gemini-2.5-flash').contextWindow).toBe(1048576);
    expect(getDefaultModelCapabilities('ollama', 'qwen3.5:4b').contextWindow).toBe(4096);
  });
});
