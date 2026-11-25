import {
  type ChatChunk,
  type HealthStatus,
  type Message,
  type ModelCapabilities,
  type ModelInfo,
  ProviderError,
  estimateMessageTokens,
} from '@fam/shared';
import type { PrivacyGate } from '../../privacy/index.js';
import type { ProviderAdapter, ProviderChatRequest } from '../ProviderAdapter.js';
import { getDefaultModelCapabilities } from '../capabilities.js';
import { MistralClient } from './mistralClient.js';
import { toMistralMessages, validateMistralTools } from './mistralMapper.js';

export interface MistralProviderOptions {
  baseUrl?: string;
  apiKey?: string;
  timeoutMs?: number;
  maxRetries?: number;
  privacyGate?: PrivacyGate;
  fetchImpl?: typeof fetch;
  modelCaps?: Record<string, Partial<ModelCapabilities>>;
}

export class MistralProviderAdapter implements ProviderAdapter {
  public readonly id = 'mistral' as const;
  public readonly kind = 'cloud' as const;
  private readonly client: MistralClient;
  private readonly privacyGate?: PrivacyGate;
  private readonly discoveredCaps = new Map<string, Partial<ModelCapabilities>>();
  private readonly modelCapsOverrides: Record<string, Partial<ModelCapabilities>>;

  constructor(options: MistralProviderOptions = {}) {
    this.client = new MistralClient({
      baseUrl: options.baseUrl,
      apiKey: options.apiKey,
      timeoutMs: options.timeoutMs,
      maxRetries: options.maxRetries,
      fetchImpl: options.fetchImpl,
    });
    this.privacyGate = options.privacyGate;
    this.modelCapsOverrides = options.modelCaps ?? {};
  }

  public capabilities(model: string): ModelCapabilities {
    const clean = model.replace(/^mistral:/, '');
    const discovered = this.discoveredCaps.get(clean);
    const override = this.modelCapsOverrides[clean] || this.modelCapsOverrides[`mistral:${clean}`];
    return getDefaultModelCapabilities('mistral', clean, {
      ...discovered,
      ...override,
    });
  }

  public async listModels(signal?: AbortSignal): Promise<ModelInfo[]> {
    const items = await this.client.listModels(signal);
    return items.map((item) => {
      const partial: Partial<ModelCapabilities> = {};
      if (item.max_context_length) {
        partial.contextWindow = item.max_context_length;
      }
      if (item.capabilities?.function_calling !== undefined) {
        partial.tools = item.capabilities.function_calling;
      }
      if (item.capabilities?.vision !== undefined) {
        partial.vision = item.capabilities.vision;
      }
      this.discoveredCaps.set(item.id, partial);

      return {
        id: `mistral:${item.id}`,
        provider: 'mistral',
        model: item.id,
        name: item.id,
        capabilities: this.capabilities(item.id),
        ownedBy: item.owned_by ?? 'mistralai',
      };
    });
  }

  public async health(model?: string, signal?: AbortSignal): Promise<HealthStatus> {
    if (!this.client.hasApiKey()) {
      return {
        ok: false,
        provider: 'mistral',
        reachable: false,
        authenticated: false,
        error: 'MISTRAL_API_KEY is not set',
      };
    }

    const started = Date.now();
    try {
      const models = await this.listModels(signal);
      const latencyMs = Date.now() - started;
      const available = models.map((m) => m.model);

      if (model) {
        const clean = model.replace(/^mistral:/, '');
        if (available.length > 0 && !available.includes(clean)) {
          return {
            ok: false,
            provider: 'mistral',
            reachable: true,
            authenticated: true,
            modelsAvailable: available,
            latencyMs,
            rateLimit: this.client.lastRateLimit,
            error: `Model '${clean}' not listed by Mistral API`,
          };
        }
      }

      return {
        ok: true,
        provider: 'mistral',
        reachable: true,
        authenticated: true,
        modelsAvailable: available,
        latencyMs,
        rateLimit: this.client.lastRateLimit,
      };
    } catch (err) {
      const latencyMs = Date.now() - started;
      const isAuth = err instanceof ProviderError && err.providerCode === 'AUTH';
      return {
        ok: false,
        provider: 'mistral',
        reachable: isAuth,
        authenticated: isAuth ? false : undefined,
        latencyMs,
        rateLimit: this.client.lastRateLimit,
        error: err instanceof Error ? err.message : String(err),
      };
    }
  }

  public async *chat(req: ProviderChatRequest, signal?: AbortSignal): AsyncIterable<ChatChunk> {
    const cleanModel = req.model.replace(/^mistral:/, '');
    const caps = this.capabilities(cleanModel);

    if (this.privacyGate) {
      this.privacyGate.enforce(req.messages);
    }

    const mistralMessages = toMistralMessages(req.messages, req.systemPrompt);
    const mistralTools = caps.tools ? validateMistralTools(req.tools) : undefined;

    // Final-payload privacy scan on serialized outbound messages
    if (this.privacyGate) {
      const serialized = JSON.stringify(mistralMessages);
      this.privacyGate.enforce([{ role: 'user', content: serialized }]);
    }

    const body: Record<string, unknown> = {
      model: cleanModel,
      messages: mistralMessages,
    };

    if (req.temperature !== undefined) {
      body['temperature'] = req.temperature;
    }
    if (req.maxTokens !== undefined) {
      body['max_tokens'] = req.maxTokens;
    }
    if (mistralTools && mistralTools.length > 0) {
      body['tools'] = mistralTools;
      body['parallel_tool_calls'] = caps.parallelTools;
    }
    if (req.jsonSchema && caps.jsonSchema) {
      body['response_format'] = {
        type: 'json_schema',
        json_schema: {
          name: 'fam_structured_output',
          strict: true,
          schema: req.jsonSchema,
        },
      };
    }

    yield* this.client.streamChat(body, signal);
  }

  public countTokens(msgs: Message[]): number {
    return estimateMessageTokens(msgs);
  }
}
