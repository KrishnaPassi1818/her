import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { McpHost } from '../host.js';

describe('fam-desktop MCP server stdio integration', () => {
  const binPath = path.resolve(process.cwd(), '../../target/debug/fam-desktop');

  it('connects over stdio, lists desktop tools, and executes system_info & apps_list', async () => {
    if (!fs.existsSync(binPath)) {
      // Skip if binary has not been built yet
      return;
    }

    const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'fam-desktop-it-'));
    const host = new McpHost({
      servers: {
        desktop: {
          transport: 'stdio',
          command: binPath,
          args: [],
          env: { FAM_DATA_DIR: tempDir },
          enabled: true,
          toolGroup: 'desktop.apps',
        },
      },
    });

    try {
      await host.ensureServer('desktop');
      const tools = await host.getTools();
      const names = tools.map((t) => t.name);
      expect(names).toContain('desktop.apps_list');
      expect(names).toContain('desktop.apps_search');
      expect(names).toContain('desktop.app_open');
      expect(names).toContain('desktop.open_url');
      expect(names).toContain('desktop.windows_list');
      expect(names).toContain('desktop.system_info');

      const sysRes = await host.callTool('desktop.system_info', {});
      expect(sysRes.isError).toBe(false);
      expect(sysRes.content).toContain('cpu_cores');

      const appsRes = await host.callTool('desktop.apps_list', { limit: 10 });
      expect(appsRes.isError).toBe(false);
      expect(fs.existsSync(path.join(tempDir, 'apps.toml'))).toBe(true);
    } finally {
      await host.shutdown();
      fs.rmSync(tempDir, { recursive: true, force: true });
    }
  });
});
