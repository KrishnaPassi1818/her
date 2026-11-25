import {
  type ChatChunk,
  type HealthStatus,
  type Message,
  type ModelCapabilities,
  type ModelInfo,
  estimateMessageTokens,
} from '@fam/shared';
import { OllamaAdapter, type OllamaAdapterOptions } from '../../adapters/ollama.js';
import type { ProviderAdapter, ProviderChatRequest } from '../ProviderAdapter.js';
import { getDefaultModelCapabilities } from '../capabilities.js';

export interface OllamaProviderOptions {
  host?: string;
  keepAlive?: string;
  defaultNumCtx?: number;
  modelCaps?: Record<string, Partial<ModelCapabilities>>;
}

export class OllamaProviderAdapter implements ProviderAdapter {
  public readonly id = 'ollama' as const;
  public readonly kind = 'local' as const;
  private readonly host: string;
  private readonly keepAlive: string;
  private readonly defaultNumCtx: number;
  private readonly modelCaps: Record<string, Partial<ModelCapabilities>>;

  constructor(options: OllamaProviderOptions = {}) {
    this.host =
      options.host ||
      process.env['FAM_OLLAMA_HOST'] ||
      process.env['HX_OLLAMA_HOST'] ||
      'http://127.0.0.1:11434';
    this.keepAlive = options.keepAlive || '10m';
    this.defaultNumCtx = options.defaultNumCtx ?? 4096;
    this.modelCaps = options.modelCaps ?? {};
  }

  private createModelAdapter(model: string): OllamaAdapter {
    const clean = model.replace(/^ollama:/, '');
    const caps = this.capabilities(clean);
    const opts: OllamaAdapterOptions = {
      host: this.host,
      model: clean,
      numCtx: caps.contextWindow,
      numGpu: caps.placement === 'cpu' ? 0 : undefined,
      keepAlive: this.keepAlive,
      caps: {
        tools: caps.tools,
        parallelTools: caps.parallelTools,
        vision: caps.vision,
        jsonSchemaFormat: caps.jsonSchema,
        maxCtx: caps.contextWindow,
      },
    };
    return new OllamaAdapter(opts);
  }

  public capabilities(model: string): ModelCapabilities {
    const clean = model.replace(/^ollama:/, '');
    const override = this.modelCaps[clean] || this.modelCaps[`ollama:${clean}`];
    return getDefaultModelCapabilities('ollama', clean, {
      contextWindow: override?.contextWindow ?? this.defaultNumCtx,
      ...override,
    });
  }

  public async listModels(signal?: AbortSignal): Promise<ModelInfo[]> {
    const res = await fetch(`${this.host}/api/tags`, { signal });
    if (!res.ok) {
      throw new Error(`Ollama /api/tags failed with HTTP ${res.status}`);
    }
    const data = (await res.json()) as {
      models?: Array<{ name: string; model?: string }>;
    };
    return (data.models ?? []).map((m) => {
      const name = m.name || m.model || '';
      return {
        id: `ollama:${name}`,
        provider: 'ollama',
        model: name,
        name,
        capabilities: this.capabilities(name),
        ownedBy: 'local',
      };
    });
  }

  public async health(model?: string, signal?: AbortSignal): Promise<HealthStatus> {
    const started = Date.now();
    try {
      const models = await this.listModels(signal);
      const latencyMs = Date.now() - started;
      const available = models.map((m) => m.model);
      if (model) {
        const clean = model.replace(/^ollama:/, '');
        const found = available.some((m) => m === clean || m.startsWith(`${clean}:`));
        if (!found) {
          return {
            ok: false,
            provider: 'ollama',
            reachable: true,
            modelsAvailable: available,
            latencyMs,
            error: `Model '${clean}' not pulled in Ollama`,
          };
        }
      }
      return {
        ok: true,
        provider: 'ollama',
        reachable: true,
        modelsAvailable: available,
        latencyMs,
      };
    } catch (err) {
      return {
        ok: false,
        provider: 'ollama',
        reachable: false,
        latencyMs: Date.now() - started,
        error: err instanceof Error ? err.message : String(err),
      };
    }
  }

  public chat(req: ProviderChatRequest, signal?: AbortSignal): AsyncIterable<ChatChunk> {
    const adapter = this.createModelAdapter(req.model);
    return adapter.chat(req, signal);
  }

  public countTokens(msgs: Message[]): number {
    return estimateMessageTokens(msgs);
  }

  public async warm(model: string): Promise<void> {
    const adapter = this.createModelAdapter(model);
    await adapter.warm();
  }

  public async unload(model: string): Promise<void> {
    const adapter = this.createModelAdapter(model);
    await adapter.unload();
  }
}
