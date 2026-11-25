import {
  type ChatChunk,
  type HealthStatus,
  type Message,
  type ModelCapabilities,
  type ModelInfo,
  estimateMessageTokens,
} from '@fam/shared';
import { GeminiAdapter } from '../../adapters/gemini.js';
import type { PrivacyGate } from '../../privacy/index.js';
import type { ProviderAdapter, ProviderChatRequest } from '../ProviderAdapter.js';
import { getDefaultModelCapabilities } from '../capabilities.js';

export interface GeminiProviderOptions {
  apiKey?: string;
  requestsPerMinute?: number;
  maxRetries?: number;
  privacyGate?: PrivacyGate;
}

const KNOWN_GEMINI_MODELS = [
  'gemini-2.5-flash',
  'gemini-2.5-pro',
  'gemini-2.0-flash',
];

export class GeminiProviderAdapter implements ProviderAdapter {
  public readonly id = 'gemini' as const;
  public readonly kind = 'cloud' as const;
  private readonly options: GeminiProviderOptions;

  constructor(options: GeminiProviderOptions = {}) {
    this.options = options;
  }

  private getApiKey(): string {
    return this.options.apiKey ?? process.env['GEMINI_API_KEY'] ?? '';
  }

  private createModelAdapter(model: string): GeminiAdapter {
    const clean = model.replace(/^gemini:/, '');
    return new GeminiAdapter({
      apiKey: this.getApiKey(),
      model: clean,
      requestsPerMinute: this.options.requestsPerMinute,
      maxRetries: this.options.maxRetries,
      privacyGate: this.options.privacyGate,
    });
  }

  public capabilities(model: string): ModelCapabilities {
    const clean = model.replace(/^gemini:/, '');
    return getDefaultModelCapabilities('gemini', clean);
  }

  public async listModels(): Promise<ModelInfo[]> {
    return KNOWN_GEMINI_MODELS.map((m) => ({
      id: `gemini:${m}`,
      provider: 'gemini',
      model: m,
      name: m,
      capabilities: this.capabilities(m),
      ownedBy: 'google',
    }));
  }

  public async health(): Promise<HealthStatus> {
    const key = this.getApiKey();
    if (!key) {
      return {
        ok: false,
        provider: 'gemini',
        reachable: false,
        authenticated: false,
        error: 'GEMINI_API_KEY is not set',
      };
    }
    return {
      ok: true,
      provider: 'gemini',
      reachable: true,
      authenticated: true,
      modelsAvailable: KNOWN_GEMINI_MODELS,
    };
  }

  public chat(req: ProviderChatRequest, signal?: AbortSignal): AsyncIterable<ChatChunk> {
    const adapter = this.createModelAdapter(req.model);
    return adapter.chat(req, signal);
  }

  public async countTokens(msgs: Message[], model: string): Promise<number> {
    try {
      const adapter = this.createModelAdapter(model);
      return await adapter.countTokens(msgs);
    } catch {
      return estimateMessageTokens(msgs);
    }
  }
}
