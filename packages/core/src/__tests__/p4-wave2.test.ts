import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  ExplorationLedger,
  isDestructiveControl,
  isGuardedFocusWindow,
} from '../tools/exploration.js';
import { HookManager } from '../loop/hooks.js';
import { spawnSubagent, filterToolsForSubagent } from '../loop/subagent.js';
import {
  loadProjectInstructions,
  loadSkills,
  resolveCustomSlashCommand,
} from '../prompts/project-instructions.js';
import { CheckpointManager } from '../backup/checkpoints.js';
import type { ModelAdapter, ChatChunk, ToolDescriptor } from '@fam/shared';

describe('Phase 4 Wave 2 Features & Guards', () => {
  it('tracks exploration ledger, frontier, revisits, and destructive/focus guards (G4/G5)', () => {
    const ledger = new ExplorationLedger();
    expect(ledger.add({ id: 'p1', urlOrState: '/home', summary: 'Landing page', controls: ['/settings', '/about'] })).toEqual({ added: true, revisit: false });
    expect(ledger.add({ id: 'p1b', urlOrState: '/home', summary: 'Landing page' })).toEqual({ added: false, revisit: true });
    expect(ledger.frontier()).toEqual(['/settings', '/about']);
    expect(ledger.report()).toContain('Unvisited Frontier (2)');

    // G5 destructive control guard
    expect(isDestructiveControl('Delete all data')).toBe(true);
    expect(isDestructiveControl('Pay now')).toBe(true);
    expect(isDestructiveControl('View profile', 'GET')).toBe(false);

    // G4 focus guard
    expect(isGuardedFocusWindow('kitty — sudo apt update').guarded).toBe(true);
    expect(isGuardedFocusWindow('Polkit Authentication Dialog').guarded).toBe(true);
    expect(isGuardedFocusWindow('fx-edit', 'password text').guarded).toBe(true);
    expect(isGuardedFocusWindow('fx-edit — notes.txt').guarded).toBe(false);
  });

  it('executes PreToolUse/PostToolUse hooks and supports blocking', async () => {
    const hooks = new HookManager();
    hooks.register('PreToolUse', (p) => {
      if (p.toolName === 'forbidden') return { blocked: true, reason: 'policy' };
      return { modifiedArgs: { ...p.args, tagged: true } };
    });

    const blocked = await hooks.run({ event: 'PreToolUse', toolName: 'forbidden', args: {} });
    expect(blocked.blocked).toBe(true);

    const allowed = await hooks.run({ event: 'PreToolUse', toolName: 'fs_read', args: { path: 'a.ts' } });
    expect(allowed.blocked).toBe(false);
    expect(allowed.modifiedArgs).toEqual({ path: 'a.ts', tagged: true });
  });

  it('spawns isolated subagents with read-only filtering, depth limit, and 500-token cap', async () => {
    const tools: ToolDescriptor[] = [
      {
        name: 'fs_read',
        alias: 'fs_read',
        description: 'Read',
        tier: 0,
        category: 'fs',
        timeoutMs: 1000,
        annotations: { readOnlyHint: true },
        inputSchema: { type: 'object', properties: {} },
      },
      {
        name: 'fs_write',
        alias: 'fs_write',
        description: 'Write',
        tier: 1,
        category: 'fs',
        timeoutMs: 1000,
        annotations: { readOnlyHint: false },
        inputSchema: { type: 'object', properties: {} },
      },
    ];
    expect(filterToolsForSubagent('explore', tools).map((t) => t.name)).toEqual(['fs_read']);

    const mockAdapter: ModelAdapter = {
      id: 'ollama:qwen3.5:4b',
      caps: { tools: true, parallelTools: false, vision: false, jsonSchemaFormat: true, maxCtx: 8192 },
      async *chat(): AsyncIterable<ChatChunk> {
        yield { delta: 'Summary: '.padEnd(2500, 'x') };
      },
      countTokens: (m) => m.length * 10,
    };

    const res = await spawnSubagent({
      type: 'explore',
      prompt: 'Summarize repo',
      adapter: mockAdapter,
      tools,
      maxSummaryTokens: 500,
    });
    expect(res.truncated).toBe(true);
    await expect(
      spawnSubagent({ type: 'explore', prompt: 'deep', adapter: mockAdapter, depth: 2, maxDepth: 2 }),
    ).rejects.toThrow(/depth limit/);
  });

  it('loads hierarchical FAM.md/AGENTS.md, skills, custom commands, and rewinds checkpoints', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-p4-'));
    const sub = path.join(tmp, 'sub');
    fs.mkdirSync(path.join(tmp, '.fam', 'skills', 'review'), { recursive: true });
    fs.mkdirSync(path.join(tmp, '.fam', 'commands'), { recursive: true });
    fs.mkdirSync(sub, { recursive: true });
    fs.writeFileSync(path.join(tmp, 'AGENTS.md'), 'Root agents rule');
    fs.writeFileSync(path.join(sub, 'FAM.md'), 'Sub FAM rule');
    fs.writeFileSync(
      path.join(tmp, '.fam', 'skills', 'review', 'SKILL.md'),
      '---\nname: code-review\ndescription: Review diffs\n---\nCheck tests.',
    );
    fs.writeFileSync(path.join(tmp, '.fam', 'commands', 'greet.md'), 'Hello $ARGUMENTS!');

    const instructions = loadProjectInstructions(sub);
    expect(instructions[0]?.filename).toBe('FAM.md');
    expect(instructions.some((i) => i.filename === 'AGENTS.md')).toBe(true);

    const skills = loadSkills(tmp);
    expect(skills[0]?.name).toBe('code-review');
    expect(resolveCustomSlashCommand('/greet', 'world', tmp)).toBe('Hello world!');

    const targetFile = path.join(tmp, 'a.txt');
    fs.writeFileSync(targetFile, 'v1');
    const cpMgr = new CheckpointManager();
    cpMgr.save(1, [{ role: 'user', content: 'turn 1' }], [targetFile]);
    fs.writeFileSync(targetFile, 'v2');
    const rewound = cpMgr.rewind(1);
    expect(rewound?.messages).toHaveLength(1);
    expect(fs.readFileSync(targetFile, 'utf8')).toBe('v1');

    fs.rmSync(tmp, { recursive: true, force: true });
  });
});
