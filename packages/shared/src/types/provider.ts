import { z } from 'zod';
import { ModelError } from '../errors/index.js';

export const ProviderIdSchema = z.enum(['ollama', 'gemini', 'mistral']);
export type ProviderId = z.infer<typeof ProviderIdSchema>;

export const ProviderKindSchema = z.enum(['local', 'cloud']);
export type ProviderKind = z.infer<typeof ProviderKindSchema>;

export const ModelRefSchema = z.object({
  provider: ProviderIdSchema,
  model: z.string().min(1),
  raw: z.string().min(1),
});
export type ModelRef = z.infer<typeof ModelRefSchema>;

export const ModelCapabilitiesSchema = z.object({
  contextWindow: z.number().int().positive(),
  maxOutput: z.number().int().positive().default(4096),
  tools: z.boolean().default(true),
  parallelTools: z.boolean().default(false),
  jsonSchema: z.boolean().default(true),
  streaming: z.boolean().default(true),
  vision: z.boolean().default(false),
  placement: z.enum(['gpu', 'cpu', 'remote']).optional(),
});
export type ModelCapabilities = z.infer<typeof ModelCapabilitiesSchema>;

export const ModelInfoSchema = z.object({
  id: z.string(), // canonical "provider:model"
  provider: ProviderIdSchema,
  model: z.string(),
  name: z.string().optional(),
  capabilities: ModelCapabilitiesSchema.optional(),
  ownedBy: z.string().optional(),
});
export type ModelInfo = z.infer<typeof ModelInfoSchema>;

export const RateLimitInfoSchema = z.object({
  limitRequests: z.number().optional(),
  remainingRequests: z.number().optional(),
  limitTokens: z.number().optional(),
  remainingTokens: z.number().optional(),
  resetAt: z.string().optional(),
});
export type RateLimitInfo = z.infer<typeof RateLimitInfoSchema>;

export const HealthStatusSchema = z.object({
  ok: z.boolean(),
  provider: ProviderIdSchema,
  reachable: z.boolean(),
  authenticated: z.boolean().optional(),
  modelsAvailable: z.array(z.string()).optional(),
  latencyMs: z.number().optional(),
  error: z.string().optional(),
  rateLimit: RateLimitInfoSchema.optional(),
});
export type HealthStatus = z.infer<typeof HealthStatusSchema>;

export const ProviderErrorCodeSchema = z.enum([
  'AUTH',
  'RATE_LIMIT',
  'QUOTA',
  'CONTEXT_LENGTH',
  'SERVER',
  'NETWORK',
  'TIMEOUT',
  'BAD_REQUEST',
  'UNKNOWN',
]);
export type ProviderErrorCode = z.infer<typeof ProviderErrorCodeSchema>;

export interface ProviderErrorOptions {
  code: ProviderErrorCode;
  provider: ProviderId;
  statusCode?: number;
  retryable?: boolean;
  retryAfterMs?: number;
  details?: unknown;
}

export class ProviderError extends ModelError {
  public readonly providerCode: ProviderErrorCode;
  public readonly provider: ProviderId;
  public readonly statusCode?: number;
  public readonly retryable: boolean;
  public readonly retryAfterMs?: number;

  constructor(message: string, options: ProviderErrorOptions) {
    super(message, {
      isRateLimit: options.code === 'RATE_LIMIT',
      isTimeout: options.code === 'TIMEOUT',
      details: options.details,
    });
    this.name = 'ProviderError';
    this.providerCode = options.code;
    this.provider = options.provider;
    this.statusCode = options.statusCode;
    this.retryable =
      options.retryable ??
      (options.code === 'RATE_LIMIT' ||
        options.code === 'SERVER' ||
        options.code === 'NETWORK' ||
        options.code === 'TIMEOUT');
    this.retryAfterMs = options.retryAfterMs;
  }
}
