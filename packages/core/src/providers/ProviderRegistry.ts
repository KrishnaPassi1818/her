import {
  type HealthStatus,
  type ModelAdapter,
  type ModelCapabilities,
  type ModelRef,
  type ProviderId,
  PrivacyBlocked,
} from '@fam/shared';
import { isCloudProvider, parseModelRef } from './ModelRef.js';
import { type ProviderAdapter, ProviderModelAdapter } from './ProviderAdapter.js';

interface CachedHealth {
  status: HealthStatus;
  expiresAt: number;
}

export class ProviderRegistry {
  private readonly providers = new Map<ProviderId, ProviderAdapter>();
  private readonly healthCache = new Map<ProviderId, CachedHealth>();
  private localOnly = false;

  constructor(options?: { localOnly?: boolean }) {
    this.localOnly = options?.localOnly ?? false;
  }

  public setLocalOnly(localOnly: boolean): void {
    this.localOnly = localOnly;
  }

  public isLocalOnly(): boolean {
    return this.localOnly;
  }

  public register(adapter: ProviderAdapter): void {
    this.providers.set(adapter.id, adapter);
    this.healthCache.delete(adapter.id);
  }

  public unregister(id: ProviderId): void {
    this.providers.delete(id);
    this.healthCache.delete(id);
  }

  public get(id: ProviderId): ProviderAdapter | undefined {
    return this.providers.get(id);
  }

  public require(id: ProviderId): ProviderAdapter {
    const adapter = this.providers.get(id);
    if (!adapter) {
      throw new Error(`Provider '${id}' is not registered.`);
    }
    return adapter;
  }

  public list(): ProviderAdapter[] {
    return Array.from(this.providers.values());
  }

  public resolve(
    modelRefOrString: string | ModelRef,
    options?: { localOnly?: boolean },
  ): { adapter: ProviderAdapter; ref: ModelRef; modelAdapter: ModelAdapter } {
    const ref = typeof modelRefOrString === 'string' ? parseModelRef(modelRefOrString) : modelRefOrString;
    const enforceLocalOnly = options?.localOnly ?? this.localOnly;

    if (enforceLocalOnly && isCloudProvider(ref.provider)) {
      throw new PrivacyBlocked(
        ref.raw,
        `Cloud provider '${ref.provider}' is blocked because --local-only mode is active.`,
      );
    }

    const adapter = this.require(ref.provider);
    if (enforceLocalOnly && adapter.kind === 'cloud') {
      throw new PrivacyBlocked(
        ref.raw,
        `Cloud provider '${ref.provider}' is blocked because --local-only mode is active.`,
      );
    }

    return {
      adapter,
      ref,
      modelAdapter: new ProviderModelAdapter(adapter, ref.model),
    };
  }

  public capabilities(modelRefOrString: string | ModelRef): ModelCapabilities {
    const ref = typeof modelRefOrString === 'string' ? parseModelRef(modelRefOrString) : modelRefOrString;
    const adapter = this.require(ref.provider);
    return adapter.capabilities(ref.model);
  }

  public async getHealthCached(
    id: ProviderId,
    ttlMs = 30_000,
    model?: string,
    signal?: AbortSignal,
  ): Promise<HealthStatus> {
    const now = Date.now();
    const cached = this.healthCache.get(id);
    if (cached && cached.expiresAt > now) {
      return cached.status;
    }

    const adapter = this.providers.get(id);
    if (!adapter) {
      return {
        ok: false,
        provider: id,
        reachable: false,
        error: `Provider '${id}' is not registered`,
      };
    }

    const status = await adapter.health(model, signal);
    this.healthCache.set(id, { status, expiresAt: now + ttlMs });
    return status;
  }

  public clearHealthCache(id?: ProviderId): void {
    if (id) {
      this.healthCache.delete(id);
    } else {
      this.healthCache.clear();
    }
  }
}
