import { describe, expect, it } from 'vitest';
import { McpRegistryBridge } from '../registry.js';

describe('McpRegistryBridge toolGroup and taintedOutput metadata', () => {
  it('propagates server-level and override toolGroup and taintedOutput', () => {
    const bridge = new McpRegistryBridge({
      'desktop.apps_list': {
        toolGroup: 'desktop.apps',
      },
      'desktop.clipboard_read': {
        toolGroup: 'desktop.clipboard',
        taintedOutput: true,
      },
    });

    bridge.registerServerTools(
      'desktop',
      [
        {
          name: 'apps_list',
          description: 'List apps',
          inputSchema: { type: 'object', properties: {} },
          annotations: { readOnlyHint: true },
        },
        {
          name: 'clipboard_read',
          description: 'Read clipboard',
          inputSchema: { type: 'object', properties: {} },
          annotations: { readOnlyHint: true },
        },
        {
          name: 'system_info',
          description: 'System info',
          inputSchema: { type: 'object', properties: {} },
          annotations: { readOnlyHint: true },
        },
      ],
      'desktop.general',
    );

    expect(bridge.resolve('desktop.apps_list')?.descriptor.toolGroup).toBe('desktop.apps');
    expect(bridge.resolve('desktop.clipboard_read')?.descriptor.taintedOutput).toBe(true);
    expect(bridge.resolve('desktop.system_info')?.descriptor.toolGroup).toBe('desktop.general');

    expect(bridge.getDescriptorsByGroup('desktop.*')).toHaveLength(3);
    expect(bridge.getDescriptorsByGroup('desktop.apps')).toHaveLength(1);
  });
});
