import { z } from 'zod';
import { ToolTierSchema } from './tool.js';

export const GeneralConfigSchema = z.object({
  defaultModel: z.string().default('ollama:qwen3.5:4b'),
  defaultRole: z.string().default('assistant'),
  fallbackModel: z.string().default('gemini:gemini-2.5-flash'),
  logLevel: z.enum(['debug', 'info', 'warn', 'error']).default('info'),
  dataDir: z.string().default('~/.fam'),
  maxSteps: z.number().default(30),
  maxWallTimeMs: z.number().default(300000), // 5 minutes
});
export type GeneralConfig = z.infer<typeof GeneralConfigSchema>;

export const ModelProfileSchema = z.object({
  provider: z.enum(['ollama', 'gemini', 'mistral']),
  model: z.string(),
  placement: z.enum(['gpu', 'cpu', 'api']).default('gpu'),
  numCtx: z.number().default(4096),
  numGpu: z.number().optional(),
  keepAlive: z.string().default('10m'),
  temperature: z.number().default(0.7),
  caps: z.object({
    tools: z.boolean().default(true),
    parallelTools: z.boolean().default(false),
    vision: z.boolean().default(false),
    jsonSchemaFormat: z.boolean().default(true),
    maxCtx: z.number().default(4096),
  }),
});
export type ModelProfile = z.infer<typeof ModelProfileSchema>;

export const ModelsConfigSchema = z.object({
  models: z.record(ModelProfileSchema),
});
export type ModelsConfig = z.infer<typeof ModelsConfigSchema>;

export const PolicyRuleSchema = z.object({
  allow: z.array(z.string()).default([]),
  deny: z.array(z.string()).default([]),
  commandPrefixAllowlist: z.array(z.string()).default([
    'git status',
    'git diff',
    'git log',
    'pnpm test',
    'npm test',
    'cargo test',
  ]),
  toolTierOverrides: z.record(ToolTierSchema).default({}),
});
export type PolicyRule = z.infer<typeof PolicyRuleSchema>;

export const PrivacyConfigSchema = z.object({
  localOnlyPaths: z.array(z.string()).default([
    '**/.env*',
    '**/secrets/**',
    '**/*.pem',
    '**/*.key',
  ]),
  secretRegexes: z.array(z.string()).default([
    '(?:AIza[0-9A-Za-z\\-_]{35})', // Google API Key
    '(?:sk-[a-zA-Z0-9]{48})',      // OpenAI Key
    '(?:ghp_[0-9a-zA-Z]{36})',     // GitHub Personal Access Token
    '(?:[a-zA-Z0-9_-]*:[a-zA-Z0-9_-]+@[a-zA-Z0-9.-]+)', // Basic auth
  ]),
  failClosed: z.boolean().default(true),
});
export type PrivacyConfig = z.infer<typeof PrivacyConfigSchema>;

export const ServerConfigSchema = z.object({
  transport: z.enum(['stdio', 'http']).default('stdio'),
  command: z.string().optional(),
  args: z.array(z.string()).default([]),
  env: z.record(z.string()).default({}),
  url: z.string().url().optional(),
  headers: z.record(z.string()).default({}),
  autoStart: z.boolean().default(false),
  enabled: z.boolean().default(true),
  toolGroup: z.string().optional(),
});
export type ServerConfig = z.infer<typeof ServerConfigSchema>;

export const ServersConfigSchema = z.object({
  servers: z.record(ServerConfigSchema).default({}),
});
export type ServersConfig = z.infer<typeof ServersConfigSchema>;

export const IntentSchema = z.enum(['coding', 'office', 'web', 'system', 'general']);
export type Intent = z.infer<typeof IntentSchema>;

export const PrivacyLevelSchema = z.enum(['normal', 'local_only']);
export type PrivacyLevel = z.infer<typeof PrivacyLevelSchema>;

export const RoutingRuleSchema = z.object({
  intent: IntentSchema.optional(),
  minComplexity: z.number().optional(),
  maxComplexity: z.number().optional(),
  privacy: PrivacyLevelSchema.optional(),
  chain: z.array(z.string()),
});
export type RoutingRule = z.infer<typeof RoutingRuleSchema>;

export const ProviderModeSchema = z.enum(['local', 'mistral', 'auto']);
export type ProviderMode = z.infer<typeof ProviderModeSchema>;

export const OllamaProviderConfigSchema = z.object({
  baseUrl: z.string().default('http://127.0.0.1:11434'),
  keepAlive: z.string().default('10m'),
});

export const MistralProviderConfigSchema = z.object({
  baseUrl: z.string().default('https://api.mistral.ai/v1'),
  apiKeyEnv: z.string().default('MISTRAL_API_KEY'),
  timeoutS: z.number().positive().default(120),
  maxRetries: z.number().int().min(0).default(4),
  rateLimitRpm: z.number().int().min(0).default(0),
  enabled: z.boolean().default(true),
});

export const GeminiProviderConfigSchema = z.object({
  apiKeyEnv: z.string().default('GEMINI_API_KEY'),
  requestsPerMinute: z.number().int().positive().default(15),
  maxRetries: z.number().int().min(0).default(3),
  enabled: z.boolean().default(true),
});

export const ProvidersConfigSchema = z.object({
  ollama: OllamaProviderConfigSchema.default({}),
  mistral: MistralProviderConfigSchema.default({}),
  gemini: GeminiProviderConfigSchema.default({}),
});
export type ProvidersConfig = z.infer<typeof ProvidersConfigSchema>;

export const RoleRoutingTableSchema = z.object({
  assistant: z.string().optional(),
  coder: z.string().optional(),
  planner: z.string().optional(),
  router: z.string().optional(),
});
export type RoleRoutingTable = z.infer<typeof RoleRoutingTableSchema>;

export const AutoEscalationConfigSchema = z.object({
  escalateWhen: z
    .array(z.string())
    .default(['context_over_local_window', 'retries_exhausted', 'complexity_high']),
  requireConfirmOnEscalation: z.boolean().default(true),
  fallbackToLocal: z.boolean().default(false),
});
export type AutoEscalationConfig = z.infer<typeof AutoEscalationConfigSchema>;

export const CloudLimitsConfigSchema = z.object({
  maxCloudTokensPerSession: z.number().int().positive().default(200000),
  maxCloudRequestsPerMinute: z.number().int().positive().default(30),
  warnAtPercent: z.number().min(1).max(100).default(80),
});
export type CloudLimitsConfig = z.infer<typeof CloudLimitsConfigSchema>;

export const ModelPriceSchema = z.object({
  inputPerMtok: z.number().min(0).default(0),
  outputPerMtok: z.number().min(0).default(0),
});
export type ModelPrice = z.infer<typeof ModelPriceSchema>;

export const RoutingConfigSchema = z.object({
  mode: ProviderModeSchema.optional(),
  defaultChain: z.array(z.string()).default(['ollama:qwen3.5:4b', 'gemini:gemini-2.5-flash']),
  rules: z.array(RoutingRuleSchema).default([]),
  local: RoleRoutingTableSchema.optional(),
  mistral: RoleRoutingTableSchema.optional(),
  auto: AutoEscalationConfigSchema.optional(),
});
export type RoutingConfig = z.infer<typeof RoutingConfigSchema>;

export const FamConfigSchema = z.object({
  general: GeneralConfigSchema.default({}),
  models: ModelsConfigSchema.default({ models: {} }),
  policy: PolicyRuleSchema.default({}),
  privacy: PrivacyConfigSchema.default({}),
  servers: ServersConfigSchema.default({ servers: {} }),
  routing: RoutingConfigSchema.default({
    mode: 'local',
    defaultChain: ['ollama:qwen3.5:4b', 'gemini:gemini-2.5-flash'],
    rules: [],
  }),
  providers: ProvidersConfigSchema.default({}),
  limits: CloudLimitsConfigSchema.default({}),
  prices: z.record(ModelPriceSchema).default({}),
});
export type FamConfig = z.infer<typeof FamConfigSchema>;

export const HxConfigSchema = FamConfigSchema;
export type HxConfig = FamConfig;
