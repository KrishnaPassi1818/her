import { BudgetExceeded, type CloudLimitsConfig, type ModelPrice } from '@fam/shared';

export interface CloudUsageSnapshot {
  inputTokens: number;
  outputTokens: number;
  totalTokens: number;
  requestsInLastMinute: number;
  estimatedCostUsd: number;
  percentUsed: number;
  warningTriggered: boolean;
}

export class CloudBudgetTracker {
  private inputTokens = 0;
  private outputTokens = 0;
  private totalTokens = 0;
  private estimatedCostUsd = 0;
  private readonly requestTimestamps: number[] = [];
  private warningEmitted = false;

  constructor(
    private readonly limits: CloudLimitsConfig = {
      maxCloudTokensPerSession: 200000,
      maxCloudRequestsPerMinute: 30,
      warnAtPercent: 80,
    },
    private readonly prices: Record<string, ModelPrice> = {},
  ) {}

  public checkBeforeRequest(now = Date.now()): void {
    if (this.totalTokens >= this.limits.maxCloudTokensPerSession) {
      throw new BudgetExceeded(this.totalTokens, this.limits.maxCloudTokensPerSession, 'cloud tokens');
    }

    const cutoff = now - 60_000;
    while (this.requestTimestamps.length > 0 && this.requestTimestamps[0]! < cutoff) {
      this.requestTimestamps.shift();
    }

    if (this.requestTimestamps.length >= this.limits.maxCloudRequestsPerMinute) {
      throw new BudgetExceeded(
        this.requestTimestamps.length,
        this.limits.maxCloudRequestsPerMinute,
        'cloud requests/min',
      );
    }

    this.requestTimestamps.push(now);
  }

  public recordUsage(
    modelRef: string,
    usage: { promptTokens?: number; completionTokens?: number; totalTokens?: number },
  ): { warning?: string } {
    const input = usage.promptTokens ?? 0;
    const output = usage.completionTokens ?? 0;
    const total = usage.totalTokens ?? input + output;

    this.inputTokens += input;
    this.outputTokens += output;
    this.totalTokens += total;

    const price = this.prices[modelRef];
    if (price) {
      this.estimatedCostUsd +=
        (input / 1_000_000) * price.inputPerMtok + (output / 1_000_000) * price.outputPerMtok;
    }

    const pct = (this.totalTokens / this.limits.maxCloudTokensPerSession) * 100;
    if (!this.warningEmitted && pct >= this.limits.warnAtPercent) {
      this.warningEmitted = true;
      return {
        warning: `Cloud token usage reached ${Math.round(pct)}% (${this.totalTokens}/${this.limits.maxCloudTokensPerSession})`,
      };
    }

    return {};
  }

  public getSnapshot(now = Date.now()): CloudUsageSnapshot {
    const cutoff = now - 60_000;
    const recent = this.requestTimestamps.filter((t) => t >= cutoff).length;
    return {
      inputTokens: this.inputTokens,
      outputTokens: this.outputTokens,
      totalTokens: this.totalTokens,
      requestsInLastMinute: recent,
      estimatedCostUsd: Number(this.estimatedCostUsd.toFixed(6)),
      percentUsed: Number(((this.totalTokens / this.limits.maxCloudTokensPerSession) * 100).toFixed(1)),
      warningTriggered: this.warningEmitted,
    };
  }
}
