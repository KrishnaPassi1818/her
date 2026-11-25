import fs from 'fs';
import path from 'path';
import os from 'os';
import { parse } from 'smol-toml';
import {
  FamConfigSchema,
  type FamConfig,
} from '@fam/shared';
export { FamConfigSchema, type FamConfig, HxConfigSchema, type HxConfig } from '@fam/shared';

export function resolvePath(p: string): string {
  if (p.startsWith('~/') || p === '~') {
    return path.join(os.homedir(), p.slice(1));
  }
  return path.resolve(p);
}

export function ensureFamDirs(dataDir: string): void {
  const resolved = resolvePath(dataDir);
  const dirs = [
    resolved,
    path.join(resolved, 'blobs'),
    path.join(resolved, 'traces'),
    path.join(resolved, 'sessions'),
    path.join(resolved, 'backups'),
    path.join(resolved, 'db'),
    path.join(resolved, 'prompts'),
    path.join(resolved, 'cache'),
  ];
  for (const d of dirs) {
    if (!fs.existsSync(d)) {
      fs.mkdirSync(d, { recursive: true });
    }
  }
}

export const ensureHarnessDirs = ensureFamDirs;

export interface LoadConfigOptions {
  configDir?: string; // Bundled defaults directory
  dataDir?: string;   // User data directory (e.g. ~/.fam)
  projectDir?: string; // Project root containing optional .fam/ overrides
  env?: Record<string, string | undefined>;
}

function expandEnvVars(value: unknown): unknown {
  if (typeof value === 'string') {
    return value.replace(/\$\{([A-Z0-9_]+)\}/gi, (_, varName) => process.env[varName] || '');
  }
  if (Array.isArray(value)) {
    return value.map(expandEnvVars);
  }
  if (typeof value === 'object' && value !== null) {
    const res: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      res[k] = expandEnvVars(v);
    }
    return res;
  }
  return value;
}

function tryReadToml(filePath: string): Record<string, unknown> | null {
  if (!fs.existsSync(filePath)) return null;
  const content = fs.readFileSync(filePath, 'utf-8');
  try {
    const parsed = parse(content) as Record<string, unknown>;
    return expandEnvVars(parsed) as Record<string, unknown>;
  } catch (err) {
    const loc =
      err && typeof err === 'object' && 'line' in err
        ? ` (line ${String((err as { line?: unknown }).line)}${'column' in err ? `:${String((err as { column?: unknown }).column)}` : ''})`
        : '';
    throw new Error(`Failed to parse TOML file at ${filePath}${loc}: ${err instanceof Error ? err.message : String(err)}`);
  }
}

export function loadConfig(options: LoadConfigOptions = {}): FamConfig {
  const env = options.env || process.env;
  const rawDataDir = env['FAM_DATA_DIR'] || env['HX_DATA_DIR'] || options.dataDir || '~/.fam';
  const dataDir = resolvePath(rawDataDir);

  // Initialize directory layout
  ensureFamDirs(dataDir);

  // Locate bundled defaults
  const bundledDir = options.configDir
    ? resolvePath(options.configDir)
    : path.resolve(process.cwd(), 'config');

  const files = [
    'default.toml',
    'models.toml',
    'policy.toml',
    'privacy.toml',
    'servers.toml',
    'routing.toml',
    'providers.toml',
  ];
  const merged: Record<string, unknown> = {};

  const projectFamDir = path.join(resolvePath(options.projectDir || process.cwd()), '.fam');
  const mergeTomlInto = (parsed: Record<string, unknown> | null) => {
    if (!parsed) return;
    for (const [key, val] of Object.entries(parsed)) {
      if (
        typeof val === 'object' &&
        val !== null &&
        !Array.isArray(val) &&
        typeof merged[key] === 'object' &&
        merged[key] !== null
      ) {
        merged[key] = { ...(merged[key] as Record<string, unknown>), ...val };
      } else {
        merged[key] = val;
      }
    }
  };

  for (const file of files) {
    const userFile = path.join(dataDir, file);
    const bundledFile = path.join(bundledDir, file);
    const projectFile = path.join(projectFamDir, file);

    let baseParsed: Record<string, unknown> | null = null;
    if (fs.existsSync(userFile)) {
      baseParsed = tryReadToml(userFile);
    } else if (fs.existsSync(bundledFile)) {
      baseParsed = tryReadToml(bundledFile);
      // Copy default to user dataDir if not present
      try {
        fs.copyFileSync(bundledFile, userFile);
      } catch {
        // best effort copy
      }
    }
    mergeTomlInto(baseParsed);

    if (projectFamDir !== dataDir && fs.existsSync(projectFile)) {
      mergeTomlInto(tryReadToml(projectFile));
    }
  }

  // Normalize routing section if present
  let routingConfig: Record<string, unknown> = {};
  if (merged['routing'] && typeof merged['routing'] === 'object') {
    const r = merged['routing'] as Record<string, unknown>;
    const defaultChain = (r['default_chain'] || r['defaultChain']) as string[] | undefined;
    const rawRules = (r['rules'] || []) as Record<string, unknown>[];
    const rules = rawRules.map((rule) => ({
      intent: rule['intent'],
      minComplexity: rule['min_complexity'] ?? rule['minComplexity'],
      maxComplexity: rule['max_complexity'] ?? rule['maxComplexity'],
      privacy: rule['privacy'],
      chain: rule['chain'] ?? [],
    }));
    const rawAuto = (r['auto'] || {}) as Record<string, unknown>;
    routingConfig = {
      mode: r['mode'] ?? 'local',
      defaultChain: defaultChain || ['ollama:qwen3.5:4b', 'gemini:gemini-2.5-flash'],
      rules,
      ...(r['local'] ? { local: r['local'] } : {}),
      ...(r['mistral'] ? { mistral: r['mistral'] } : {}),
      ...(r['auto']
        ? {
            auto: {
              escalateWhen: rawAuto['escalate_when'] ?? rawAuto['escalateWhen'],
              requireConfirmOnEscalation:
                rawAuto['require_confirm_on_escalation'] ?? rawAuto['requireConfirmOnEscalation'],
              fallbackToLocal: rawAuto['fallback_to_local'] ?? rawAuto['fallbackToLocal'],
            },
          }
        : {}),
    };
  }

  // Normalize providers, limits, and prices sections if present
  const rawProviders = (merged['providers'] || {}) as Record<string, Record<string, unknown>>;
  const providersConfig = {
    ...(rawProviders['ollama']
      ? {
          ollama: {
            baseUrl: rawProviders['ollama']['base_url'] ?? rawProviders['ollama']['baseUrl'],
            keepAlive: rawProviders['ollama']['keep_alive'] ?? rawProviders['ollama']['keepAlive'],
          },
        }
      : {}),
    ...(rawProviders['mistral']
      ? {
          mistral: {
            baseUrl: rawProviders['mistral']['base_url'] ?? rawProviders['mistral']['baseUrl'],
            apiKeyEnv: rawProviders['mistral']['api_key_env'] ?? rawProviders['mistral']['apiKeyEnv'],
            timeoutS: rawProviders['mistral']['timeout_s'] ?? rawProviders['mistral']['timeoutS'],
            maxRetries: rawProviders['mistral']['max_retries'] ?? rawProviders['mistral']['maxRetries'],
            rateLimitRpm:
              rawProviders['mistral']['rate_limit_rpm'] ?? rawProviders['mistral']['rateLimitRpm'],
            enabled: rawProviders['mistral']['enabled'],
          },
        }
      : {}),
    ...(rawProviders['gemini']
      ? {
          gemini: {
            apiKeyEnv: rawProviders['gemini']['api_key_env'] ?? rawProviders['gemini']['apiKeyEnv'],
            requestsPerMinute:
              rawProviders['gemini']['requests_per_minute'] ??
              rawProviders['gemini']['requestsPerMinute'],
            maxRetries: rawProviders['gemini']['max_retries'] ?? rawProviders['gemini']['maxRetries'],
            enabled: rawProviders['gemini']['enabled'],
          },
        }
      : {}),
  };

  const rawLimits = (merged['limits'] || {}) as Record<string, unknown>;
  const limitsConfig =
    Object.keys(rawLimits).length > 0
      ? {
          maxCloudTokensPerSession:
            rawLimits['max_cloud_tokens_per_session'] ?? rawLimits['maxCloudTokensPerSession'],
          maxCloudRequestsPerMinute:
            rawLimits['max_cloud_requests_per_minute'] ?? rawLimits['maxCloudRequestsPerMinute'],
          warnAtPercent: rawLimits['warn_at_percent'] ?? rawLimits['warnAtPercent'],
        }
      : undefined;

  const rawPrices = (merged['prices'] || {}) as Record<string, Record<string, unknown>>;
  const pricesConfig: Record<string, { inputPerMtok?: unknown; outputPerMtok?: unknown }> = {};
  for (const [k, v] of Object.entries(rawPrices)) {
    if (v && typeof v === 'object') {
      pricesConfig[k] = {
        inputPerMtok: v['input_per_mtok'] ?? v['inputPerMtok'],
        outputPerMtok: v['output_per_mtok'] ?? v['outputPerMtok'],
      };
    }
  }

  // Handle section mappings if files structure directly under [general], [policy], etc.
  const configCandidate: Record<string, unknown> = {
    general: merged['general'] || {},
    models: merged['models'] ? { models: merged['models'] } : { models: {} },
    policy: merged['policy'] || {},
    privacy: merged['privacy'] || {},
    servers: merged['servers'] ? { servers: merged['servers'] } : { servers: {} },
    routing: Object.keys(routingConfig).length > 0 ? routingConfig : undefined,
    providers: Object.keys(providersConfig).length > 0 ? providersConfig : undefined,
    limits: limitsConfig,
    prices: Object.keys(pricesConfig).length > 0 ? pricesConfig : undefined,
  };

  // Environment overrides
  const general = configCandidate['general'] as Record<string, unknown>;
  if (env['FAM_DEFAULT_MODEL'] || env['HX_DEFAULT_MODEL']) {
    general['defaultModel'] = env['FAM_DEFAULT_MODEL'] || env['HX_DEFAULT_MODEL'];
  }
  if (env['FAM_DEFAULT_ROLE'] || env['HX_DEFAULT_ROLE']) {
    general['defaultRole'] = env['FAM_DEFAULT_ROLE'] || env['HX_DEFAULT_ROLE'];
  }
  if (env['FAM_LOG_LEVEL'] || env['HX_LOG_LEVEL']) {
    general['logLevel'] = env['FAM_LOG_LEVEL'] || env['HX_LOG_LEVEL'];
  }
  if (env['FAM_FALLBACK_MODEL'] || env['HX_FALLBACK_MODEL']) {
    general['fallbackModel'] = env['FAM_FALLBACK_MODEL'] || env['HX_FALLBACK_MODEL'];
  }
  general['dataDir'] = dataDir;

  const validation = FamConfigSchema.safeParse(configCandidate);
  if (!validation.success) {
    const issues = validation.error.issues
      .map((i) => `- [${i.path.join('.')}]: ${i.message}`)
      .join('\n');
    throw new Error(`Configuration validation failed:\n${issues}`);
  }

  return validation.data;
}
