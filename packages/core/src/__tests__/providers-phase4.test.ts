import { describe, it, expect } from 'vitest';
import path from 'node:path';
import os from 'node:os';
import fs from 'node:fs';
import {
  ContextManager,
  getBudgetFromCapabilities,
  getContextProfile,
  getDefaultModelCapabilities,
  ToolRetriever,
  ModelScheduler,
} from '../index.js';
import { MemoryDatabase } from '../memory/db.js';
import type { Message } from '@fam/shared';

describe('Phase 4: Context, Tools, Scheduler & Memory Integration (T24-T28)', () => {
  it('derives small/large context profiles from ModelCapabilities', () => {
    const mistralCaps = getDefaultModelCapabilities('mistral', 'mistral-large-latest');
    const localCaps = getDefaultModelCapabilities('ollama', 'qwen3.5:4b');

    expect(getContextProfile(mistralCaps)).toBe('large');
    expect(getContextProfile(localCaps)).toBe('small');

    const largeBudget = getBudgetFromCapabilities(mistralCaps);
    const smallBudget = getBudgetFromCapabilities(localCaps);
    expect(largeBudget.numCtx).toBe(128000);
    expect(smallBudget.numCtx).toBe(4096);
  });

  it('adjusts recommended ToolRetriever topK for cloud vs local providers', () => {
    const retriever = new ToolRetriever({ defaultTopK: 6 });
    expect(retriever.getRecommendedTopK('local')).toBe(6);
    expect(retriever.getRecommendedTopK('cloud')).toBe(15);
  });

  it('compacts/trims a large history before switching Mistral -> local 4k', async () => {
    const mgr = new ContextManager({ modelId: 'mistral:mistral-large-latest' });
    const longHistory: Message[] = [];
    for (let i = 0; i < 20; i++) {
      longHistory.push({
        role: 'user',
        content: `Turn ${i}: ` + 'detailed context '.repeat(60),
      });
      longHistory.push({
        role: 'assistant',
        content: `Reply ${i}: ` + 'acknowledged '.repeat(60),
      });
    }

    const localCaps = getDefaultModelCapabilities('ollama', 'qwen3.5:4b');
    const res = await mgr.prepareForModelSwitch(localCaps, 'System prompt', [], longHistory);

    expect(res.compacted).toBe(true);
    expect(res.accounting.exceedsBudget).toBe(false);
    expect(res.messages.length).toBeLessThan(longHistory.length);
  });

  it('treats mistral:* as cloud in ModelScheduler so it bypasses GPU mutex', () => {
    const scheduler = new ModelScheduler();
    expect(scheduler.isCloudModel('mistral:mistral-small-latest')).toBe(true);
    expect(scheduler.isGpuModel('mistral:mistral-small-latest')).toBe(false);
  });

  it('stores embedding_model in MemoryDB metadata and refuses to mix models', () => {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-mem-p4-'));
    const dbPath = path.join(tmpDir, 'memory.db');
    const db = new MemoryDatabase({ dbPath });
    try {
      expect(db.getEmbeddingModel()).toBe('nomic-embed-text');
      expect(() => db.assertEmbeddingModel('ollama:nomic-embed-text')).not.toThrow();
      expect(() => db.assertEmbeddingModel('mistral-embed')).toThrow(/mismatch/i);
    } finally {
      db.close();
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  });
});
