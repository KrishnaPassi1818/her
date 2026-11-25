import { PrivacyBlocked } from '@fam/shared';

/**
 * Known external LLM API hostnames blocked under constraint H1 (--local-only).
 */
export const BLOCKED_LLM_HOSTS = [
  'generativelanguage.googleapis.com',
  'aiplatform.googleapis.com',
  'api.mistral.ai',
  'api.openai.com',
  'api.anthropic.com',
  'api.cohere.ai',
  'api.cohere.com',
  'api.together.xyz',
  'api.groq.com',
  'api.deepseek.com',
  'openrouter.ai',
] as const;

let originalFetch: typeof globalThis.fetch | null = null;
let guardActive = false;

export function extractHostname(input: string | URL | Request): string | null {
  try {
    const rawUrl =
      typeof input === 'string'
        ? input
        : input instanceof URL
          ? input.toString()
          : input.url;
    const parsed = new URL(rawUrl, 'http://localhost');
    return parsed.hostname.toLowerCase();
  } catch {
    return null;
  }
}

export function isBlockedLlmHost(input: string | URL | Request): boolean {
  const host = extractHostname(input);
  if (!host) return false;
  return BLOCKED_LLM_HOSTS.some(
    (blocked) => host === blocked || host.endsWith(`.${blocked}`),
  );
}

/**
 * Installs a process-wide fetch guard that blocks outbound requests to known
 * hosted LLM APIs (constraint H1). Idempotent.
 */
export function installLocalOnlyNetworkGuard(): void {
  if (guardActive) return;
  originalFetch = globalThis.fetch;
  const baseFetch = originalFetch;

  globalThis.fetch = (async (
    input: Parameters<typeof globalThis.fetch>[0],
    init?: Parameters<typeof globalThis.fetch>[1],
  ): ReturnType<typeof globalThis.fetch> => {
    if (isBlockedLlmHost(input)) {
      const host = extractHostname(input) ?? String(input);
      throw new PrivacyBlocked(
        host,
        `[H1] Outbound LLM API request blocked in --local-only mode: ${host}`,
      );
    }
    return baseFetch(input, init);
  }) as typeof globalThis.fetch;

  guardActive = true;
}

/**
 * Restores original globalThis.fetch (for unit tests only).
 */
export function uninstallLocalOnlyNetworkGuard(): void {
  if (!guardActive || !originalFetch) return;
  globalThis.fetch = originalFetch;
  originalFetch = null;
  guardActive = false;
}

export function isLocalOnlyNetworkGuardActive(): boolean {
  return guardActive;
}

export function assertLocalOnlyMode(localOnly: boolean, context: string): void {
  if (!localOnly) {
    throw new PrivacyBlocked(
      context,
      `[H1] ${context} requires --local-only mode; cloud LLM providers are forbidden.`,
    );
  }
}
