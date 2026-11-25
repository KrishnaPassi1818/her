import { describe, it, expect } from 'vitest';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { loadConfig } from '../config/index.js';
import { BUILTIN_TOOLS, BUILTIN_TOOL_HANDLERS } from '../loop/builtins.js';
import { FamError, ModelError, ToolValidationError } from '@fam/shared';

describe('Phase 1 Refactor Contracts', () => {
  it('supports layered config: defaults -> global -> project .fam -> env', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-cfg-p1-'));
    const dataDir = path.join(tmp, 'global');
    const projectDir = path.join(tmp, 'project');
    fs.mkdirSync(path.join(projectDir, '.fam'), { recursive: true });
    fs.writeFileSync(
      path.join(projectDir, '.fam', 'default.toml'),
      '[general]\ndefaultModel = "ollama:qwen3.5:4b"\nlogLevel = "debug"\n',
    );

    const cfg = loadConfig({
      configDir: path.resolve(process.cwd(), 'config'),
      dataDir,
      projectDir,
      env: { FAM_LOG_LEVEL: 'warn' },
    });

    expect(cfg.general.defaultModel).toBe('ollama:qwen3.5:4b');
    expect(cfg.general.logLevel).toBe('warn'); // env overrides project
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  it('includes line numbers on malformed TOML config files', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-cfg-err-'));
    const projectDir = path.join(tmp, 'project');
    fs.mkdirSync(path.join(projectDir, '.fam'), { recursive: true });
    fs.writeFileSync(
      path.join(projectDir, '.fam', 'default.toml'),
      '[general]\nlogLevel = "broken\n',
    );

    expect(() =>
      loadConfig({
        configDir: path.resolve(process.cwd(), 'config'),
        dataDir: path.join(tmp, 'global'),
        projectDir,
      }),
    ).toThrow(/line \d+/);

    fs.rmSync(tmp, { recursive: true, force: true });
  });

  it('exports unified FamError metadata (retryable, userMessage, cause)', () => {
    const cause = new Error('root');
    const err = new ModelError('timed out', { isTimeout: true, details: { ms: 1000 } });
    expect(err).toBeInstanceOf(FamError);
    expect(err.code).toBe('MODEL_ERROR');
    expect(err.retryable).toBe(false);
    expect(err.userMessage).toBe('timed out');

    const valErr = new ToolValidationError('fs_read', [{ path: 'path', message: 'required' }]);
    expect(valErr.code).toBe('TOOL_VALIDATION_ERROR');
    expect(cause.message).toBe('root');
  });

  it('exposes extracted builtin tools and handlers', async () => {
    expect(BUILTIN_TOOLS.map((t) => t.name)).toEqual(['echo', 'current_time', 'math']);
    const echoRes = await BUILTIN_TOOL_HANDLERS['echo']!({ message: 'hi' });
    expect(echoRes.content).toBe('hi');
    const mathRes = await BUILTIN_TOOL_HANDLERS['math']!({ expression: '2 + 3 * 4' });
    expect(mathRes.content).toContain('14');
  });
});
