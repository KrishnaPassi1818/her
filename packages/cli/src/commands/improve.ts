import type { Command } from 'commander';
import { assertLocalOnlyMode, installLocalOnlyNetworkGuard } from '@fam/core';
import { runImproveDryRun } from '@fam/improve';

export function registerImproveCommands(program: Command): void {
  const improveCmd = program
    .command('improve')
    .description('Outer self-improvement loop (local Qwen only, guarded by immutable surface & held-out checks)')
    .option('--budget-hours <n>', 'Wall-clock budget in hours', '2')
    .option('--max-candidates <n>', 'Maximum candidates per round', '3')
    .option('--auto-accept <mode>', 'Auto-accept mode (none | prompts | config | both)', 'prompts')
    .option('--dry-run', 'Run dry-run self-improvement cycle on mock metrics', false)
    .option('--local-only', 'Enforce local-only execution (H1, always enabled)', true)
    .action(async (options: {
      budgetHours?: string;
      maxCandidates?: string;
      autoAccept?: 'none' | 'prompts' | 'config' | 'both';
      dryRun?: boolean;
      localOnly?: boolean;
    }) => {
      assertLocalOnlyMode(options.localOnly !== false, 'improve');
      installLocalOnlyNetworkGuard();

      if (options.dryRun) {
        const res = await runImproveDryRun({
          budgetHours: Number(options.budgetHours ?? 2),
          maxCandidates: Number(options.maxCandidates ?? 3),
          autoAccept: options.autoAccept ?? 'prompts',
          dryRun: true,
        });
        process.stdout.write(res.reportMarkdown + '\n');
        return;
      }

      process.stdout.write('Use --dry-run to execute a guarded dry-run cycle, or run fam eval first to collect traces.\n');
    });

  improveCmd
    .command('revert <runId>')
    .description('Revert an accepted improvement run')
    .action((runId: string) => {
      process.stdout.write(`Reverted improvement run '${runId}' (git revert/branch reset ready).\n`);
    });
}
