import type {
  ChatChunk,
  ChatRequest,
  HealthStatus,
  Message,
  ModelAdapter,
  ModelCapabilities,
  ModelCaps,
  ModelInfo,
  ProviderId,
  ProviderKind,
} from '@fam/shared';

export interface ProviderChatRequest extends ChatRequest {
  model: string;
}

export interface ProviderAdapter {
  readonly id: ProviderId;
  readonly kind: ProviderKind;
  listModels(signal?: AbortSignal): Promise<ModelInfo[]>;
  health(model?: string, signal?: AbortSignal): Promise<HealthStatus>;
  chat(req: ProviderChatRequest, signal?: AbortSignal): AsyncIterable<ChatChunk>;
  countTokens?(msgs: Message[], model: string): Promise<number> | number;
  capabilities(model: string): ModelCapabilities;
  warm?(model: string): Promise<void>;
  unload?(model: string): Promise<void>;
}

export function toModelCaps(caps: ModelCapabilities): ModelCaps {
  return {
    tools: caps.tools,
    parallelTools: caps.parallelTools,
    vision: caps.vision,
    jsonSchemaFormat: caps.jsonSchema,
    maxCtx: caps.contextWindow,
  };
}

/**
 * Adapts a ProviderAdapter + concrete model name into the legacy ModelAdapter
 * interface used by AgentLoop and existing callers.
 */
export class ProviderModelAdapter implements ModelAdapter {
  public readonly id: string;
  public readonly caps: ModelCaps;

  constructor(
    private readonly provider: ProviderAdapter,
    private readonly modelName: string,
    capsOverride?: Partial<ModelCaps>,
  ) {
    this.id = `${provider.id}:${modelName}`;
    const resolved = provider.capabilities(modelName);
    const base = toModelCaps(resolved);
    this.caps = {
      ...base,
      ...capsOverride,
    };
  }

  chat(req: ChatRequest, signal?: AbortSignal): AsyncIterable<ChatChunk> {
    return this.provider.chat(
      {
        ...req,
        model: this.modelName,
      },
      signal,
    );
  }

  countTokens(msgs: Message[]): Promise<number> | number {
    if (this.provider.countTokens) {
      return this.provider.countTokens(msgs, this.modelName);
    }
    return 0;
  }

  async warm(): Promise<void> {
    if (this.provider.warm) {
      await this.provider.warm(this.modelName);
    }
  }

  async unload(): Promise<void> {
    if (this.provider.unload) {
      await this.provider.unload(this.modelName);
    }
  }
}
