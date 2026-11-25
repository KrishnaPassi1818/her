import type { Command } from 'commander';
import type { ProviderId } from '@fam/shared';
import { loadConfig } from '@fam/core';
import { buildProviderRegistry } from '../ui/index.js';

export function registerProviderCommands(program: Command): void {
  const providersCmd = program.command('providers').description('Manage and test model providers');

  providersCmd
    .command('list')
    .description('List registered providers, key status, and reachability')
    .option('--json', 'Output JSON')
    .action(async (options: { json?: boolean }) => {
      const config = loadConfig();
      const registry = buildProviderRegistry(config);
      const results = await Promise.all(
        registry.list().map(async (p) => {
          const health = await p.health().catch((err) => ({
            ok: false,
            provider: p.id,
            reachable: false,
            error: err instanceof Error ? err.message : String(err),
          }));
          return {
            id: p.id,
            kind: p.kind,
            ...health,
          };
        }),
      );

      if (options.json) {
        console.log(JSON.stringify(results, null, 2));
        return;
      }

      for (const r of results) {
        const badge = r.kind === 'local' ? '⌂' : '☁';
        const status = r.ok ? 'OK' : `FAIL (${r.error || 'unreachable'})`;
        const modelsCount =
          'modelsAvailable' in r && r.modelsAvailable ? ` · ${r.modelsAvailable.length} models` : '';
        console.log(`${badge} ${r.id.padEnd(8)} [${r.kind}] ${status}${modelsCount}`);
      }
    });

  providersCmd
    .command('test')
    .description('Run connectivity, model list, and 1-token chat smoke test against a provider')
    .argument('<provider>', 'Provider id (ollama | gemini | mistral)')
    .option('--model <model>', 'Specific model name to test')
    .action(async (providerArg: string, options: { model?: string }) => {
      const config = loadConfig();
      const registry = buildProviderRegistry(config);
      const adapter = registry.get(providerArg as ProviderId);
      if (!adapter) {
        console.error(`Unknown provider '${providerArg}'. Available: ${registry.list().map((p) => p.id).join(', ')}`);
        process.exit(1);
      }

      const health = await adapter.health();
      console.log(`Health: ${health.ok ? 'OK' : `FAIL (${health.error})`}`);
      if (!health.ok) {
        process.exit(1);
      }

      const models = await adapter.listModels();
      console.log(`Models (${models.length}): ${models.slice(0, 6).map((m) => m.name).join(', ')}${models.length > 6 ? '...' : ''}`);

      const testModel = options.model || models[0]?.name || 'mistral-small-latest';
      console.log(`Running 1-token chat smoke test on '${providerArg}:${testModel}'...`);
      let output = '';
      for await (const chunk of adapter.chat({
        model: testModel,
        messages: [{ role: 'user', content: 'Reply with OK' }],
        maxTokens: 4,
      })) {
        if (chunk.delta) output += chunk.delta;
      }
      console.log(`Response: ${JSON.stringify(output.trim())}`);
    });
}
