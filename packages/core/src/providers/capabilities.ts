import type { ModelCapabilities, ProviderId } from '@fam/shared';

const MISTRAL_PROFILES: Record<string, ModelCapabilities> = {
  'mistral-small-latest': {
    contextWindow: 32768,
    maxOutput: 8192,
    tools: true,
    parallelTools: true,
    jsonSchema: true,
    streaming: true,
    vision: false,
    placement: 'remote',
  },
  'mistral-large-latest': {
    contextWindow: 128000,
    maxOutput: 8192,
    tools: true,
    parallelTools: true,
    jsonSchema: true,
    streaming: true,
    vision: false,
    placement: 'remote',
  },
  'codestral-latest': {
    contextWindow: 256000,
    maxOutput: 8192,
    tools: true,
    parallelTools: true,
    jsonSchema: true,
    streaming: true,
    vision: false,
    placement: 'remote',
  },
  'devstral-latest': {
    contextWindow: 128000,
    maxOutput: 8192,
    tools: true,
    parallelTools: true,
    jsonSchema: true,
    streaming: true,
    vision: false,
    placement: 'remote',
  },
  'pixtral-large-latest': {
    contextWindow: 128000,
    maxOutput: 8192,
    tools: true,
    parallelTools: true,
    jsonSchema: true,
    streaming: true,
    vision: true,
    placement: 'remote',
  },
};

export function getDefaultModelCapabilities(
  provider: ProviderId,
  model: string,
  overrides?: Partial<ModelCapabilities>,
): ModelCapabilities {
  let base: ModelCapabilities;

  if (provider === 'mistral') {
    const exact = MISTRAL_PROFILES[model];
    if (exact) {
      base = { ...exact };
    } else if (model.includes('codestral')) {
      base = { ...MISTRAL_PROFILES['codestral-latest']! };
    } else if (model.includes('large') || model.includes('devstral')) {
      base = { ...MISTRAL_PROFILES['mistral-large-latest']! };
    } else if (model.includes('pixtral')) {
      base = { ...MISTRAL_PROFILES['pixtral-large-latest']! };
    } else {
      base = { ...MISTRAL_PROFILES['mistral-small-latest']! };
    }
  } else if (provider === 'gemini') {
    base = {
      contextWindow: 1048576,
      maxOutput: 8192,
      tools: true,
      parallelTools: true,
      jsonSchema: true,
      streaming: true,
      vision: true,
      placement: 'remote',
    };
  } else {
    // ollama defaults
    const isSmall4b = model.includes('4b') || model.includes('1.5b') || model.includes('qwen3.5');
    base = {
      contextWindow: isSmall4b ? 4096 : 8192,
      maxOutput: 4096,
      tools: true,
      parallelTools: false,
      jsonSchema: true,
      streaming: true,
      vision: model.includes('qwen3.5') || model.includes('llava'),
      placement: model.includes('1.5b') || model.includes('embed') ? 'cpu' : 'gpu',
    };
  }

  return {
    ...base,
    ...overrides,
  };
}
