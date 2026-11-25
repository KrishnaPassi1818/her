import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it, afterEach } from 'vitest';
import { PermissionGate } from '../tools/permission.js';
import { ToolRetriever } from '../tools/retriever.js';
import type { ToolDescriptor } from '@fam/shared';

describe('Phase 0 Foundations: PermissionGate & ToolRetriever', () => {
  const tempFiles: string[] = [];

  afterEach(() => {
    for (const f of tempFiles.splice(0)) {
      if (fs.existsSync(f)) {
        fs.unlinkSync(f);
      }
    }
  });

  it('pause_all blocks all tool execution immediately', () => {
    const gate = new PermissionGate();
    expect(gate.check('fs.read_file', 0, { path: 'README.md' }).granted).toBe(true);

    gate.setPauseAll(true, 'emergency stop');
    expect(gate.isPaused()).toBe(true);

    const res0 = gate.check('fs.read_file', 0, { path: 'README.md' });
    expect(res0.granted).toBe(false);
    expect(res0.requiresPrompt).toBe(false);
    expect(res0.reason).toContain('emergency stop');

    gate.setPauseAll(false);
    expect(gate.check('fs.read_file', 0, { path: 'README.md' }).granted).toBe(true);
  });

  it('fam panic lock file blocks tool execution across instances', () => {
    const lockPath = path.join(os.tmpdir(), `fam-panic-test-${Date.now()}.lock`);
    tempFiles.push(lockPath);

    const gate = new PermissionGate({ panicLockPath: lockPath });
    expect(gate.isPaused()).toBe(false);

    fs.writeFileSync(lockPath, 'panic', 'utf-8');
    expect(gate.isPaused()).toBe(true);
    const blocked = gate.check('desktop.apps_list', 0);
    expect(blocked.granted).toBe(false);
    expect(blocked.requiresPrompt).toBe(false);
  });

  it('admin tools (tier >= 2) are never auto-approved even with -y / session wildcard', () => {
    const gate = new PermissionGate();
    gate.grantSession('*');
    gate.setApproveAllTier2(true);

    const adminRun = gate.check('admin.admin_run', 4, { program: 'pacman' });
    expect(adminRun.granted).toBe(false);
    expect(adminRun.requiresPrompt).toBe(true);

    const adminAlias = gate.check('admin_pkg_install', 4, { pkg: 'htop' });
    expect(adminAlias.granted).toBe(false);
    expect(adminAlias.requiresPrompt).toBe(true);

    // Read-only tier 0 admin_explain remains allowed when not paused
    const adminExplain = gate.check('admin.admin_explain', 0);
    expect(adminExplain.granted).toBe(true);
  });

  it('taint flag forces confirmation with provenance on tier >= 2 tools', () => {
    const gate = new PermissionGate();
    gate.grantSession('desktop.app_open');

    // Untainted: session grant allows it
    expect(gate.check('desktop.app_open', 2, { app: 'code' }).granted).toBe(true);

    // Tainted: requires confirmation with provenance
    gate.setTainted(true, 'example.com');
    expect(gate.isTainted()).toBe(true);
    expect(gate.getTaintReason()).toBe('example.com');

    const taintedCheck = gate.check('desktop.app_open', 2, { app: 'code' });
    expect(taintedCheck.granted).toBe(false);
    expect(taintedCheck.requiresPrompt).toBe(true);
    expect(taintedCheck.reason).toContain('example.com');
  });

  it('ToolRetriever supports toolGroup filtering and group-aware boosting', async () => {
    const retriever = new ToolRetriever({ defaultTopK: 2 });
    const tools: ToolDescriptor[] = [
      {
        name: 'desktop.apps_list',
        alias: 'desktop_apps_list',
        description: 'List installed applications',
        inputSchema: { type: 'object', properties: {} },
        annotations: { readOnlyHint: true },
        category: 'desktop',
        toolGroup: 'desktop.apps',
        tier: 0,
        timeoutMs: 5000,
      },
      {
        name: 'desktop.window_focus',
        alias: 'desktop_window_focus',
        description: 'Focus a window by id',
        inputSchema: { type: 'object', properties: {} },
        annotations: {},
        category: 'desktop',
        toolGroup: 'desktop.windows',
        tier: 1,
        timeoutMs: 5000,
      },
      {
        name: 'fs.read_file',
        alias: 'fs_read_file',
        description: 'Read a file from disk',
        inputSchema: { type: 'object', properties: {} },
        annotations: { readOnlyHint: true },
        category: 'fs',
        tier: 0,
        timeoutMs: 5000,
      },
    ];

    for (const t of tools) {
      retriever.registerTool(t);
    }

    expect(retriever.getToolsByGroup('desktop.*')).toHaveLength(2);
    expect(retriever.getToolsByGroup('desktop.apps')).toHaveLength(1);

    const retrieved = await retriever.retrieve('list', { toolGroups: ['desktop.apps'] }, 1);
    expect(retrieved.some((t) => t.name === 'desktop.apps_list')).toBe(true);
  });
});
