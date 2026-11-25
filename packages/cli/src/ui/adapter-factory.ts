import {
  GeminiProviderAdapter,
  MistralProviderAdapter,
  OllamaProviderAdapter,
  PrivacyGate,
  ProviderRegistry,
  isCloudProvider,
  parseModelRef,
} from '@fam/core';
import type { FamConfig, ModelAdapter, ModelProfile } from '@fam/shared';

export interface CreateAdapterOptions {
  modelId: string;
  config: FamConfig;
  localOnly?: boolean;
  privacyGate?: PrivacyGate;
}

export function buildProviderRegistry(config: FamConfig, options?: { localOnly?: boolean; privacyGate?: PrivacyGate }): ProviderRegistry {
  const registry = new ProviderRegistry({ localOnly: options?.localOnly ?? false });
  const privacyGate = options?.privacyGate ?? new PrivacyGate(config.privacy);

  registry.register(
    new OllamaProviderAdapter({
      host:
        process.env['FAM_OLLAMA_HOST'] ||
        process.env['HX_OLLAMA_HOST'] ||
        config.providers?.ollama?.baseUrl ||
        'http://127.0.0.1:11434',
      keepAlive: config.providers?.ollama?.keepAlive || '10m',
    }),
  );

  if (!options?.localOnly && config.providers?.gemini?.enabled !== false) {
    const geminiEnv = config.providers?.gemini?.apiKeyEnv || 'GEMINI_API_KEY';
    registry.register(
      new GeminiProviderAdapter({
        apiKey: process.env[geminiEnv] || '',
        requestsPerMinute: config.providers?.gemini?.requestsPerMinute,
        maxRetries: config.providers?.gemini?.maxRetries,
        privacyGate,
      }),
    );
  }

  if (!options?.localOnly && config.providers?.mistral?.enabled !== false) {
    const mistralEnv = config.providers?.mistral?.apiKeyEnv || 'MISTRAL_API_KEY';
    registry.register(
      new MistralProviderAdapter({
        baseUrl: config.providers?.mistral?.baseUrl,
        apiKey: process.env[mistralEnv] || '',
        timeoutMs: (config.providers?.mistral?.timeoutS ?? 120) * 1000,
        maxRetries: config.providers?.mistral?.maxRetries ?? 4,
        privacyGate,
      }),
    );
  }

  return registry;
}

export function createAdapter(options: CreateAdapterOptions): ModelAdapter {
  const { modelId, config, localOnly, privacyGate } = options;
  const ref = parseModelRef(modelId);

  if (localOnly && isCloudProvider(ref.provider)) {
    throw new Error(`Model '${modelId}' requested, but --local-only is active.`);
  }

  if (ref.provider === 'gemini') {
    const envName = config.providers?.gemini?.apiKeyEnv || 'GEMINI_API_KEY';
    if (!process.env[envName]) {
      throw new Error(`${envName} is required to run '${modelId}'. Set it or use a local model.`);
    }
  } else if (ref.provider === 'mistral') {
    const envName = config.providers?.mistral?.apiKeyEnv || 'MISTRAL_API_KEY';
    if (!process.env[envName]) {
      throw new Error(`${envName} is required to run '${modelId}'. Set it or use a local model.`);
    }
  }

  const registry = buildProviderRegistry(config, { localOnly, privacyGate });
  const { modelAdapter } = registry.resolve(ref, { localOnly });

  // Apply configured ModelProfile overrides if present
  const profile = (config.models.models[modelId] ||
    config.models.models[ref.raw] ||
    config.models.models[ref.model]) as ModelProfile | undefined;

  if (profile?.caps) {
    modelAdapter.caps = {
      ...modelAdapter.caps,
      ...profile.caps,
      maxCtx: profile.numCtx || profile.caps.maxCtx || modelAdapter.caps.maxCtx,
    };
  }

  return modelAdapter;
}
