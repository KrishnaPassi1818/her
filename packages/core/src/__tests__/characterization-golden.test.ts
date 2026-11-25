import { describe, it, expect } from 'vitest';
import { AgentLoop } from '../loop/index.js';
import { ToolExecutor, type ToolHandler } from '../tools/executor.js';
import { PermissionGate } from '../tools/permission.js';
import { ContextManager } from '../context/manager.js';
import type { ModelAdapter, ChatRequest, ChatChunk, ToolDescriptor } from '@fam/shared';

describe('Phase 0 Characterization & Golden Transcripts', () => {
  it('captures deterministic golden transcript for AgentLoop multi-turn tool call', async () => {
    let turn = 0;
    const mockAdapter: ModelAdapter = {
      id: 'mock:qwen-golden',
      caps: { tools: true, parallelTools: false, vision: false, jsonSchemaFormat: true, maxCtx: 8192 },
      async *chat(_req: ChatRequest): AsyncIterable<ChatChunk> {
        turn++;
        if (turn === 1) {
          yield {
            delta: 'Checking time. ',
            toolCalls: [{ id: 'tc_1', name: 'current_time', args: {} }],
            usage: { promptTokens: 100, completionTokens: 20 },
          };
        } else {
          yield {
            delta: 'Done.',
            usage: { promptTokens: 130, completionTokens: 10 },
          };
        }
      },
      countTokens: () => 50,
    };

    const loop = new AgentLoop({ adapter: mockAdapter });
    const trace: Array<{ type: string; name?: string; state?: string; response?: string }> = [];

    for await (const ev of loop.run([{ role: 'user', content: 'What time is it?' }])) {
      if (ev.type === 'state_change') {
        trace.push({ type: 'state_change', state: ev.state });
      } else if (ev.type === 'tool_call') {
        trace.push({ type: 'tool_call', name: ev.toolCall.name });
      } else if (ev.type === 'tool_result') {
        trace.push({ type: 'tool_result', name: ev.toolResult.name });
      } else if (ev.type === 'finish') {
        trace.push({ type: 'finish', response: ev.response });
      }
    }

    expect(trace.map((t) => t.type)).toContain('tool_call');
    expect(trace.map((t) => t.type)).toContain('tool_result');
    expect(trace[trace.length - 1]).toEqual({ type: 'finish', response: 'Done.' });
    expect(trace.filter((t) => t.type === 'state_change').length).toBeGreaterThanOrEqual(4);
  });

  it('characterizes ToolExecutor parallel reads and serial writes', async () => {
    const order: string[] = [];
    const readTool: ToolDescriptor = {
      name: 'fs.read',
      alias: 'fs_read',
      description: 'Read',
      tier: 0,
      category: 'fs',
      timeoutMs: 5000,
      annotations: { readOnlyHint: true },
      inputSchema: { type: 'object', properties: { path: { type: 'string' } }, required: ['path'] },
    };
    const writeTool: ToolDescriptor = {
      name: 'fs.write',
      alias: 'fs_write',
      description: 'Write',
      tier: 1,
      category: 'fs',
      timeoutMs: 5000,
      annotations: { readOnlyHint: false },
      inputSchema: { type: 'object', properties: { path: { type: 'string' } }, required: ['path'] },
    };

    const descriptors = new Map<string, ToolDescriptor>([
      ['fs_read', readTool],
      ['fs_write', writeTool],
    ]);
    const handlers = new Map<string, ToolHandler>([
      [
        'fs_read',
        async (args: Record<string, unknown>) => {
          order.push(`read_start:${String(args.path)}`);
          await new Promise((r) => setTimeout(r, 15));
          order.push(`read_end:${String(args.path)}`);
          return { content: `data:${String(args.path)}` };
        },
      ],
      [
        'fs_write',
        async (args: Record<string, unknown>) => {
          order.push(`write_start:${String(args.path)}`);
          await new Promise((r) => setTimeout(r, 15));
          order.push(`write_end:${String(args.path)}`);
          return { content: 'ok' };
        },
      ],
    ]);

    const executor = new ToolExecutor({
      permissionGate: new PermissionGate({ allow: ['fs_read', 'fs_write'] }),
    });

    const results = await executor.executeBatch(
      [
        { id: '1', name: 'fs_read', args: { path: 'a.txt' } },
        { id: '2', name: 'fs_read', args: { path: 'b.txt' } },
        { id: '3', name: 'fs_write', args: { path: 'c.txt' } },
        { id: '4', name: 'fs_write', args: { path: 'd.txt' } },
      ],
      descriptors,
      handlers,
    );

    expect(results.map((r) => r.callId)).toEqual(['1', '2', '3', '4']);
    expect(results.every((r) => !r.isError)).toBe(true);
    const firstWriteIdx = order.indexOf('write_start:c.txt');
    expect(order.indexOf('read_start:a.txt')).toBeLessThan(firstWriteIdx);
    expect(order.indexOf('read_start:b.txt')).toBeLessThan(firstWriteIdx);
    expect(order.indexOf('write_end:c.txt')).toBeLessThan(order.indexOf('write_start:d.txt'));
  });

  it('characterizes PermissionGate deny-overrides-allow and tier defaults', () => {
    const gate = new PermissionGate({
      allow: ['fs_*'],
      deny: ['fs_delete'],
    });

    expect(gate.check('fs_read_file', 0, {}).granted).toBe(true);
    expect(gate.check('fs_delete', 2, {}).granted).toBe(false);
    expect(gate.check('fs_delete', 2, {}).requiresPrompt).toBe(false);
  });

  it('characterizes ContextManager budget enforcement', async () => {
    const cm = new ContextManager({ modelId: 'ollama:qwen3.5:4b' });
    const result = await cm.prepareContext(
      'You are a helpful assistant.',
      [],
      [
        { role: 'user', content: 'Hello' },
        { role: 'assistant', content: 'Hi! How can I help?' },
      ],
    );
    expect(result.messages.length).toBeGreaterThanOrEqual(2);
    expect(result.accounting.totalTokens).toBeLessThanOrEqual(4096);
  });
});
