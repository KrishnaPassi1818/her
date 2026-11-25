import { ModelError, ProviderError, type ChatChunk, type RateLimitInfo } from '@fam/shared';
import {
  extractRateLimitHeaders,
  mapMistralHttpError,
  mapMistralNetworkError,
  redactMistralSecrets,
} from './mistralErrors.js';
import { MistralStreamAssembler } from './mistralMapper.js';

export interface MistralClientOptions {
  baseUrl?: string;
  apiKey?: string;
  timeoutMs?: number;
  maxRetries?: number;
  fetchImpl?: typeof fetch;
}

export interface MistralModelListItem {
  id: string;
  object?: string;
  owned_by?: string;
  max_context_length?: number;
  capabilities?: {
    completion_chat?: boolean;
    function_calling?: boolean;
    vision?: boolean;
  };
}

export class MistralClient {
  private readonly baseUrl: string;
  private readonly apiKey: string;
  private readonly timeoutMs: number;
  private readonly maxRetries: number;
  private readonly fetchFn: typeof fetch;
  public lastRateLimit?: RateLimitInfo;

  constructor(options: MistralClientOptions = {}) {
    this.baseUrl = (options.baseUrl || 'https://api.mistral.ai/v1').replace(/\/+$/, '');
    this.apiKey = options.apiKey ?? process.env['MISTRAL_API_KEY'] ?? '';
    this.timeoutMs = options.timeoutMs ?? 120_000;
    this.maxRetries = options.maxRetries ?? 4;
    this.fetchFn = options.fetchImpl ?? fetch;
  }

  public hasApiKey(): boolean {
    return this.apiKey.trim().length > 0;
  }

  private async fetchWithRetry(
    url: string,
    init: RequestInit,
    signal?: AbortSignal,
  ): Promise<Response> {
    if (!this.hasApiKey()) {
      throw new ProviderError('MISTRAL_API_KEY is not set', {
        code: 'AUTH',
        provider: 'mistral',
        retryable: false,
      });
    }

    let attempt = 0;
    while (true) {
      if (signal?.aborted) {
        throw new ModelError('Request aborted by user');
      }

      const timeoutCtrl = new AbortController();
      const timer = setTimeout(() => timeoutCtrl.abort('timeout'), this.timeoutMs);
      const combinedCtrl = new AbortController();

      const onUserAbort = () => combinedCtrl.abort('user');
      const onTimeoutAbort = () => combinedCtrl.abort('timeout');
      signal?.addEventListener('abort', onUserAbort, { once: true });
      timeoutCtrl.signal.addEventListener('abort', onTimeoutAbort, { once: true });

      try {
        const res = await this.fetchFn(url, {
          ...init,
          headers: {
            'Content-Type': 'application/json',
            Authorization: `Bearer ${this.apiKey}`,
            ...(init.headers as Record<string, string> | undefined),
          },
          signal: combinedCtrl.signal,
        });

        const rl = extractRateLimitHeaders(res.headers);
        if (rl) {
          this.lastRateLimit = rl;
        }

        if (res.ok) {
          return res;
        }

        const bodyText = await res.text().catch(() => '');
        const mapped = mapMistralHttpError(res.status, bodyText, res.headers, this.apiKey);

        if (mapped.retryable && attempt < this.maxRetries) {
          attempt++;
          const jitter = Math.floor(Math.random() * 400);
          const backoff =
            mapped.retryAfterMs !== undefined
              ? mapped.retryAfterMs + jitter
              : Math.min(30_000, 1000 * Math.pow(2, attempt - 1) + jitter);
          await sleepWithAbort(backoff, signal);
          continue;
        }

        throw mapped;
      } catch (err) {
        if (signal?.aborted) {
          throw new ModelError('Request aborted by user');
        }
        if (err instanceof ProviderError || err instanceof ModelError) {
          throw err;
        }

        const isTimeout = timeoutCtrl.signal.aborted;
        const mapped = mapMistralNetworkError(err, isTimeout, this.apiKey);

        if (mapped.retryable && attempt < this.maxRetries) {
          attempt++;
          const backoff = Math.min(30_000, 1000 * Math.pow(2, attempt - 1) + Math.floor(Math.random() * 400));
          await sleepWithAbort(backoff, signal);
          continue;
        }
        throw mapped;
      } finally {
        clearTimeout(timer);
        signal?.removeEventListener('abort', onUserAbort);
        timeoutCtrl.signal.removeEventListener('abort', onTimeoutAbort);
      }
    }
  }

  public async listModels(signal?: AbortSignal): Promise<MistralModelListItem[]> {
    const res = await this.fetchWithRetry(`${this.baseUrl}/models`, { method: 'GET' }, signal);
    const data = (await res.json()) as { data?: MistralModelListItem[] };
    return data.data ?? [];
  }

  public async *streamChat(
    body: Record<string, unknown>,
    signal?: AbortSignal,
  ): AsyncIterable<ChatChunk> {
    const res = await this.fetchWithRetry(
      `${this.baseUrl}/chat/completions`,
      {
        method: 'POST',
        body: JSON.stringify({ ...body, stream: true }),
      },
      signal,
    );

    if (!res.body) {
      throw new ProviderError('Mistral response body is empty', {
        code: 'SERVER',
        provider: 'mistral',
        retryable: true,
      });
    }

    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    const assembler = new MistralStreamAssembler();
    let buffer = '';
    let sawDone = false;

    try {
      while (true) {
        if (signal?.aborted) {
          throw new ModelError('Request aborted by user');
        }
        const { done, value } = await reader.read();
        if (done) break;

        buffer += decoder.decode(value, { stream: true });
        const lines = buffer.split('\n');
        buffer = lines.pop() ?? '';

        for (const rawLine of lines) {
          const line = rawLine.trim();
          if (!line || line.startsWith(':')) continue;
          if (!line.startsWith('data:')) continue;

          const dataStr = line.slice(5).trim();
          if (dataStr === '[DONE]') {
            sawDone = true;
            const remaining = assembler.flushToolCalls();
            if (remaining.length > 0) {
              yield { delta: '', toolCalls: remaining, finishReason: 'tool_calls' };
            }
            return;
          }

          let parsed: Record<string, unknown>;
          try {
            parsed = JSON.parse(dataStr) as Record<string, unknown>;
          } catch {
            continue;
          }

          const chunk = assembler.processSsePayload(parsed);
          if (chunk) {
            yield chunk;
          }
        }
      }

      // If stream ended without [DONE], flush any buffered tool calls
      if (!sawDone) {
        const remaining = assembler.flushToolCalls();
        if (remaining.length > 0) {
          yield { delta: '', toolCalls: remaining, finishReason: 'tool_calls' };
        }
      }
    } catch (err) {
      if (signal?.aborted) {
        throw new ModelError('Request aborted by user');
      }
      if (err instanceof ProviderError || err instanceof ModelError) {
        throw err;
      }
      throw new ProviderError(
        `Mistral stream error: ${redactMistralSecrets(err instanceof Error ? err.message : String(err), this.apiKey)}`,
        { code: 'NETWORK', provider: 'mistral', retryable: true },
      );
    } finally {
      reader.releaseLock();
    }
  }
}

async function sleepWithAbort(ms: number, signal?: AbortSignal): Promise<void> {
  if (ms <= 0) return;
  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(timer);
      reject(new ModelError('Request aborted by user'));
    };
    if (signal) {
      if (signal.aborted) {
        clearTimeout(timer);
        reject(new ModelError('Request aborted by user'));
        return;
      }
      signal.addEventListener('abort', onAbort, { once: true });
    }
  });
}
