import {
  type FamConfig,
  type ProviderId,
  type ProviderMode,
  ProviderError,
  PrivacyBlocked,
} from '@fam/shared';
import { isCloudProvider, parseModelRef } from './ModelRef.js';

export type AgentRole = 'assistant' | 'coder' | 'planner' | 'router';

export interface EscalationSignals {
  contextTokens: number;
  localMaxCtx: number;
  failedToolRepairs: number;
  complexityScore: number;
  thinkHardRequested?: boolean;
  privacyAllowed: boolean;
}

export interface EscalationDecision {
  shouldEscalate: boolean;
  reason?: string;
  targetModel?: string;
  requiresConfirmation: boolean;
}

export interface FallbackDecision {
  action: 'retry' | 'offer_local' | 'auto_local' | 'compact_and_retry' | 'abort';
  reason: string;
  fallbackModel?: string;
}

export class ProviderSwitchController {
  private mode: ProviderMode;
  private pendingMode?: ProviderMode;
  private readonly roleOverrides = new Map<AgentRole, string>();
  private readonly pendingRoleOverrides = new Map<AgentRole, string>();
  private escalatedForTask = false;
  private preEscalationMode?: ProviderMode;

  constructor(
    private readonly config: FamConfig,
    private localOnly = false,
  ) {
    this.mode = localOnly ? 'local' : (config.routing.mode ?? 'local');
  }

  public setLocalOnly(localOnly: boolean): void {
    this.localOnly = localOnly;
    if (localOnly) {
      this.mode = 'local';
      this.pendingMode = undefined;
    }
  }

  public getMode(): ProviderMode {
    return this.mode;
  }

  public queueModeSwitch(nextMode: ProviderMode): void {
    if (this.localOnly && nextMode !== 'local') {
      throw new PrivacyBlocked(
        `provider:${nextMode}`,
        `Cannot switch to '${nextMode}' mode while --local-only is active.`,
      );
    }
    this.pendingMode = nextMode;
  }

  public queueModelOverride(role: AgentRole, modelRef: string): void {
    const ref = parseModelRef(modelRef);
    if (this.localOnly && isCloudProvider(ref.provider)) {
      throw new PrivacyBlocked(
        ref.raw,
        `Cannot select cloud model '${ref.raw}' while --local-only is active.`,
      );
    }
    this.pendingRoleOverrides.set(role, ref.raw);
  }

  /**
   * Apply any queued switches at a clean turn boundary.
   */
  public applyPendingSwitch(): { modeChanged: boolean; modelChanged: boolean } {
    let modeChanged = false;
    let modelChanged = false;

    if (this.pendingMode && this.pendingMode !== this.mode) {
      this.mode = this.pendingMode;
      this.pendingMode = undefined;
      modeChanged = true;
    }

    if (this.pendingRoleOverrides.size > 0) {
      for (const [role, model] of this.pendingRoleOverrides.entries()) {
        this.roleOverrides.set(role, model);
      }
      this.pendingRoleOverrides.clear();
      modelChanged = true;
    }

    return { modeChanged, modelChanged };
  }

  public resolveModelForRole(role: AgentRole = 'assistant'): string {
    const override = this.roleOverrides.get(role);
    if (override) {
      return override;
    }

    const routing = this.config.routing;
    if (this.mode === 'mistral' && !this.localOnly) {
      const defaults: Record<AgentRole, string> = {
        assistant: 'mistral:mistral-small-latest',
        coder: 'mistral:codestral-latest',
        planner: 'mistral:mistral-large-latest',
        router: 'ollama:qwen2.5:1.5b',
      };
      const table = routing.mistral ?? {};
      return table[role] || defaults[role];
    }

    const localDefaults: Record<AgentRole, string> = {
      assistant: this.config.general.defaultModel || 'ollama:qwen3.5:4b',
      coder: 'ollama:qwen2.5-coder:7b',
      planner: this.config.general.defaultModel || 'ollama:qwen3.5:4b',
      router: 'ollama:qwen2.5:1.5b',
    };
    const localTable = routing.local ?? {};
    return localTable[role] || localDefaults[role];
  }

  public evaluateEscalation(signals: EscalationSignals): EscalationDecision {
    if (this.localOnly || this.mode !== 'auto' || !signals.privacyAllowed) {
      return { shouldEscalate: false, requiresConfirmation: false };
    }

    const rules = new Set(
      this.config.routing.auto?.escalateWhen ?? [
        'context_over_local_window',
        'retries_exhausted',
        'complexity_high',
      ],
    );
    const reasons: string[] = [];

    if (rules.has('context_over_local_window') && signals.contextTokens > signals.localMaxCtx) {
      reasons.push(`context (${signals.contextTokens}) exceeds local window (${signals.localMaxCtx})`);
    }
    if (rules.has('retries_exhausted') && signals.failedToolRepairs >= 2) {
      reasons.push(`tool repair retries exhausted (${signals.failedToolRepairs})`);
    }
    if (rules.has('complexity_high') && signals.complexityScore >= 4) {
      reasons.push(`high task complexity (${signals.complexityScore})`);
    }
    if (signals.thinkHardRequested) {
      reasons.push('/think-hard requested');
    }

    if (reasons.length === 0) {
      return { shouldEscalate: false, requiresConfirmation: false };
    }

    return {
      shouldEscalate: true,
      reason: reasons.join('; '),
      targetModel: this.config.routing.mistral?.assistant || 'mistral:mistral-small-latest',
      requiresConfirmation: this.config.routing.auto?.requireConfirmOnEscalation ?? true,
    };
  }

  public escalate(targetModel?: string): void {
    if (this.localOnly) return;
    if (!this.escalatedForTask) {
      this.preEscalationMode = this.mode;
      this.escalatedForTask = true;
    }
    this.mode = 'mistral';
    if (targetModel) {
      this.roleOverrides.set('assistant', parseModelRef(targetModel).raw);
    }
  }

  public deescalate(): void {
    if (!this.escalatedForTask) return;
    this.mode = this.preEscalationMode ?? 'auto';
    this.escalatedForTask = false;
    this.preEscalationMode = undefined;
    this.roleOverrides.delete('assistant');
  }

  public evaluateFallback(err: unknown, provider: ProviderId): FallbackDecision {
    const localFallback = this.config.routing.local?.assistant || this.config.general.defaultModel;

    if (err instanceof ProviderError) {
      if (err.providerCode === 'AUTH') {
        return {
          action: 'abort',
          reason: err.message,
        };
      }
      if (err.providerCode === 'CONTEXT_LENGTH') {
        return {
          action: 'compact_and_retry',
          reason: err.message,
        };
      }
      if (err.providerCode === 'RATE_LIMIT' || err.providerCode === 'SERVER') {
        return {
          action: 'retry',
          reason: err.message,
        };
      }
      if (err.providerCode === 'TIMEOUT' || err.providerCode === 'NETWORK') {
        if (this.config.routing.auto?.fallbackToLocal) {
          return {
            action: 'auto_local',
            reason: `${provider} unreachable; auto-switching to local (${localFallback})`,
            fallbackModel: localFallback,
          };
        }
        return {
          action: 'offer_local',
          reason: `${provider} timed out or is unreachable`,
          fallbackModel: localFallback,
        };
      }
    }

    return {
      action: 'abort',
      reason: err instanceof Error ? err.message : String(err),
    };
  }
}
