import type { Command } from 'commander';
import { loadConfig } from '@fam/core';

export function registerConfigCommands(program: Command): void {
  const configCmd = program.command('config').description('Inspect and validate layered configuration');

  configCmd
    .command('show')
    .description('Show effective merged configuration (defaults -> global -> project -> env)')
    .option('--effective', 'Show effective merged configuration', true)
    .option('--json', 'Output as JSON', false)
    .action((options: { effective?: boolean; json?: boolean }) => {
      try {
        const config = loadConfig();
        if (options.json) {
          process.stdout.write(JSON.stringify(config, null, 2) + '\n');
        } else {
          process.stdout.write('# Effective fam configuration (defaults -> ~/.fam -> ./.fam -> env)\n');
          process.stdout.write(JSON.stringify(config, null, 2) + '\n');
        }
      } catch (err) {
        process.stderr.write(`Failed to load config: ${err instanceof Error ? err.message : String(err)}\n`);
        process.exit(1);
      }
    });
}
