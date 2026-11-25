import type { ModelRef, ProviderId, ProviderKind } from '@fam/shared';

const KNOWN_PROVIDERS: ReadonlySet<string> = new Set(['ollama', 'gemini', 'mistral']);

/**
 * Parse a model reference string into canonical `{ provider, model, raw }`.
 * Splits on the FIRST colon only so Ollama tags (e.g. `ollama:qwen2.5-coder:7b`)
 * survive intact. Bare names without a known provider prefix default to `ollama`.
 */
export function parseModelRef(input: string): ModelRef {
  const trimmed = input.trim();
  if (!trimmed) {
    throw new Error('Model reference cannot be empty');
  }

  const colonIdx = trimmed.indexOf(':');
  if (colonIdx > 0) {
    const prefix = trimmed.slice(0, colonIdx);
    const rest = trimmed.slice(colonIdx + 1);
    if (KNOWN_PROVIDERS.has(prefix)) {
      if (!rest) {
        throw new Error(`Model reference '${trimmed}' is missing model name after '${prefix}:'`);
      }
      return {
        provider: prefix as ProviderId,
        model: rest,
        raw: `${prefix}:${rest}`,
      };
    }
  }

  // Backward compatibility: bare names like "llama3.1:8b", "qwen3.5:4b", "gemini-2.5-flash"
  if (trimmed.startsWith('gemini-') || trimmed.startsWith('gemini_')) {
    return {
      provider: 'gemini',
      model: trimmed,
      raw: `gemini:${trimmed}`,
    };
  }

  return {
    provider: 'ollama',
    model: trimmed,
    raw: `ollama:${trimmed}`,
  };
}

export function formatModelRef(ref: Pick<ModelRef, 'provider' | 'model'>): string {
  return `${ref.provider}:${ref.model}`;
}

export function getProviderKind(provider: ProviderId): ProviderKind {
  return provider === 'ollama' ? 'local' : 'cloud';
}

export function isCloudProvider(provider: ProviderId): boolean {
  return getProviderKind(provider) === 'cloud';
}
