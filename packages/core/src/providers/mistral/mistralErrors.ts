import { ProviderError, type ProviderErrorCode, type RateLimitInfo } from '@fam/shared';

export function redactMistralSecrets(text: string, apiKey?: string): string {
  let out = text;
  if (apiKey && apiKey.length >= 6) {
    out = out.split(apiKey).join('[REDACTED_MISTRAL_KEY]');
  }
  // Redact Bearer tokens and common key shapes
  out = out.replace(/Bearer\s+[A-Za-z0-9._-]+/gi, 'Bearer [REDACTED]');
  return out;
}

export function parseRetryAfterMs(headerVal: string | null): number | undefined {
  if (!headerVal) return undefined;
  const trimmed = headerVal.trim();
  const seconds = Number(trimmed);
  if (!Number.isNaN(seconds) && Number.isFinite(seconds) && seconds >= 0) {
    return Math.ceil(seconds * 1000);
  }
  const dateMs = Date.parse(trimmed);
  if (!Number.isNaN(dateMs)) {
    const delta = dateMs - Date.now();
    return delta > 0 ? delta : 0;
  }
  return undefined;
}

export function extractRateLimitHeaders(headers: Headers): RateLimitInfo | undefined {
  const limitReq = headers.get('x-ratelimit-limit-requests') || headers.get('ratelimit-limit');
  const remReq = headers.get('x-ratelimit-remaining-requests') || headers.get('ratelimit-remaining');
  const limitTok = headers.get('x-ratelimit-limit-tokens');
  const remTok = headers.get('x-ratelimit-remaining-tokens');
  const resetAt = headers.get('x-ratelimit-reset') || headers.get('ratelimit-reset') || undefined;

  if (!limitReq && !remReq && !limitTok && !remTok && !resetAt) {
    return undefined;
  }

  return {
    limitRequests: limitReq ? Number(limitReq) : undefined,
    remainingRequests: remReq ? Number(remReq) : undefined,
    limitTokens: limitTok ? Number(limitTok) : undefined,
    remainingTokens: remTok ? Number(remTok) : undefined,
    resetAt,
  };
}

export function mapMistralHttpError(
  status: number,
  bodyText: string,
  headers?: Headers,
  apiKey?: string,
): ProviderError {
  const safeBody = redactMistralSecrets(bodyText, apiKey);
  const lower = safeBody.toLowerCase();
  const retryAfterMs = headers ? parseRetryAfterMs(headers.get('retry-after')) : undefined;

  let code: ProviderErrorCode = 'UNKNOWN';
  let userMessage = `Mistral API error (HTTP ${status})`;

  if (status === 401 || status === 403) {
    code = 'AUTH';
    userMessage = 'Mistral authentication failed (401/403). Verify MISTRAL_API_KEY is valid and active.';
  } else if (status === 429) {
    if (lower.includes('quota') || lower.includes('insufficient_quota') || lower.includes('credit')) {
      code = 'QUOTA';
      userMessage = 'Mistral API quota exceeded. Check your plan limits or billing.';
    } else {
      code = 'RATE_LIMIT';
      userMessage = `Mistral API rate limit reached (429).${retryAfterMs ? ` Retry after ${Math.ceil(retryAfterMs / 1000)}s.` : ''}`;
    }
  } else if (status === 400 || status === 422) {
    if (
      lower.includes('context') ||
      lower.includes('too many tokens') ||
      lower.includes('maximum context length') ||
      lower.includes('max_tokens')
    ) {
      code = 'CONTEXT_LENGTH';
      userMessage = 'Mistral context length exceeded. Trigger compaction or reduce history size.';
    } else {
      code = 'BAD_REQUEST';
      userMessage = `Mistral rejected the request (HTTP ${status}): ${safeBody.slice(0, 300)}`;
    }
  } else if (status >= 500) {
    code = 'SERVER';
    userMessage = `Mistral server error (HTTP ${status}).`;
  }

  return new ProviderError(userMessage, {
    code,
    provider: 'mistral',
    statusCode: status,
    retryable: code === 'RATE_LIMIT' || code === 'SERVER',
    retryAfterMs,
    details: { status, body: safeBody.slice(0, 500) },
  });
}

export function mapMistralNetworkError(err: unknown, isTimeout: boolean, apiKey?: string): ProviderError {
  const rawMsg = err instanceof Error ? err.message : String(err);
  const safeMsg = redactMistralSecrets(rawMsg, apiKey);
  if (isTimeout) {
    return new ProviderError(`Mistral request timed out: ${safeMsg}`, {
      code: 'TIMEOUT',
      provider: 'mistral',
      retryable: true,
      details: safeMsg,
    });
  }
  return new ProviderError(`Mistral network error: ${safeMsg}`, {
    code: 'NETWORK',
    provider: 'mistral',
    retryable: true,
    details: safeMsg,
  });
}
