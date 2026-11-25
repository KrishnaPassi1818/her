import { describe, it, expect } from 'vitest';
import {
  ToolValidator,
  repairToolName,
  extractJsonObject,
} from '../tools/validator.js';
import {
  shouldTriggerHandoff,
  buildDeterministicSnapshot,
  buildHandoffPacket,
  formatHandoffSeedMessages,
} from '../context/handoff.js';
import { ModelScheduler } from '../models/scheduler.js';
import { getSamplingProfile } from '../models/sampling.js';
import { StuckDetector } from '../loop/stuck-detector.js';
import type { ModelAdapter, ChatChunk } from '@fam/shared';

describe('Phase 2 Core Upgrades for Small Local Models', () => {
  it('repairs hallucinated tool names and double-encoded JSON args', () => {
    const available = ['fs_read_file', 'fs_apply_edit', 'fs_grep', 'sandbox_run_command'];
    expect(repairToolName('read_file', available)).toBe('fs_read_file');
    expect(repairToolName('fs.grep', available)).toBe('fs_grep');
    expect(repairToolName('bash', available)).toBe('sandbox_run_command');
    expect(repairToolName('fs_read_fil', available)).toBe('fs_read_file');
    expect(repairToolName('totally_unrelated_xyz_tool', available)).toBeNull();

    const validator = new ToolValidator();
    const schema = {
      type: 'object',
      properties: {
        items: { type: 'array' },
        meta: { type: 'object' },
      },
    };
    const repaired = validator.repairArguments(
      {
        items: 'Here you go: ["a", "b"] trailing text',
        meta: '{"ok": true}',
      },
      schema,
    );
    expect(repaired['items']).toEqual(['a', 'b']);
    expect(repaired['meta']).toEqual({ ok: true });
    expect(extractJsonObject('invalid')).toBeNull();
  });

  it('builds HandoffPacket via CPU compactor and falls back deterministically', async () => {
    expect(shouldTriggerHandoff(5800, 8192, 0.7)).toBe(true);
    expect(shouldTriggerHandoff(4000, 8192, 0.7)).toBe(false);

    const mockCompactor: ModelAdapter = {
      id: 'ollama:qwen2.5:1.5b',
      caps: { tools: false, parallelTools: false, vision: false, jsonSchemaFormat: true, maxCtx: 4096 },
      async *chat(): AsyncIterable<ChatChunk> {
        yield {
          delta: JSON.stringify({
            facts: ['Needle: secret-code-42'],
            decisions: ['Use TS strict mode'],
            summary: 'Compacted state with needle preserved.',
          }),
        };
      },
      countTokens: () => 50,
    };

    const packet = await buildHandoffPacket({
      generation: 1,
      goal: 'Implement feature X',
      messages: [{ role: 'user', content: 'Remember secret-code-42' }],
      needleFacts: ['secret-code-42'],
      modifiedFiles: ['src/a.ts'],
      openTodos: ['Run tests'],
      failedApproaches: ['Regex edit failed'],
      compactorAdapter: mockCompactor,
    });

    expect(packet.generation).toBe(1);
    expect(packet.summary).toBe('Compacted state with needle preserved.');
    const seeded = formatHandoffSeedMessages(packet);
    expect(seeded[0]?.content).toContain('secret-code-42');
    expect(seeded[0]?.content).toContain('Failed Approaches');

    const fallback = buildDeterministicSnapshot({
      generation: 2,
      goal: 'Fallback goal',
      messages: [{ role: 'user', content: 'Hello' }],
    });
    expect(fallback.generation).toBe(2);
  });

  it('steps down num_ctx on OOM and bypasses GPU lock for CPU models', async () => {
    const scheduler = new ModelScheduler();
    expect(scheduler.getEffectiveNumCtx('qwen3.5:4b')).toBe(8192);
    expect(scheduler.stepDownNumCtx('qwen3.5:4b')).toBe(6144);
    expect(scheduler.stepDownNumCtx('qwen3.5:4b')).toBe(4096);
    expect(scheduler.stepDownNumCtx('qwen3.5:4b')).toBe(2048);

    const res = await scheduler.withModel('qwen2.5:1.5b', async () => 'cpu-ok');
    expect(res).toBe('cpu-ok');
    expect(scheduler.getSwapCount()).toBe(0);
  });

  it('provides deterministic per-role sampling profiles', () => {
    const coder = getSamplingProfile('coder', 42);
    expect(coder.temperature).toBeLessThanOrEqual(0.1);
    expect(coder.seed).toBe(42);
    expect(getSamplingProfile('router').temperature).toBe(0);
  });

  it('detects identical call loops, oscillating edits, and consecutive failures', () => {
    const detector = new StuckDetector();
    detector.recordToolCall('fs_read_file', { path: 'a.ts' }, false);
    detector.recordToolCall('fs_read_file', { path: 'a.ts' }, false);
    expect(detector.assess().action).toBe('reread');
    detector.recordToolCall('fs_read_file', { path: 'a.ts' }, false);
    expect(detector.assess().action).toBe('replan');
    detector.recordToolCall('fs_read_file', { path: 'a.ts' }, false);
    expect(detector.assess().action).toBe('stop');

    detector.reset();
    detector.recordToolCall('fs_apply_edit', { path: 'b.ts', old: '1', new: '2' }, false);
    detector.recordToolCall('fs_apply_edit', { path: 'b.ts', old: '2', new: '1' }, false);
    detector.recordToolCall('fs_apply_edit', { path: 'b.ts', old: '1', new: '2' }, false);
    expect(detector.assess().action).toBe('narrow_scope');
  });
});
