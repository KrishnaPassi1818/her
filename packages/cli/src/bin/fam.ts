#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';

if (fs.existsSync('.env')) {
  try {
    process.loadEnvFile('.env');
  } catch {
    // ignore malformed or unreadable .env
  }
}
import { Command } from 'commander';
import { VERSION, type ProviderMode } from '@fam/shared';
import {
  loadConfig,
  Tracer,
  MemoryService,
  AgentLoop,
  PermissionGate,
  Router,
  isCloudProvider,
  parseModelRef,
  ProviderSwitchController,
  installLocalOnlyNetworkGuard,
  assertLocalOnlyMode,
} from '@fam/core';
import { McpHost } from '@fam/mcp-host';
import { runDoctor, formatDoctorTable } from '../doctor/index.js';
import { loadAllTasks, EvalRunner, saveEvalReport, formatMarkdownReport } from '@fam/evals';
import { createAdapter, launchRatatuiTui, runHeadlessBridge } from '../ui/index.js';
import { registerMcpCommands } from '../commands/mcp.js';
import { registerMemoryCommands } from '../commands/memory.js';
import { registerProviderCommands } from '../commands/providers.js';
import { registerConfigCommands } from '../commands/config.js';
import { registerImproveCommands } from '../commands/improve.js';

const program = new Command();

program
  .name('fam')
  .description('fam: local-first CLI AI agent harness')
  .version(VERSION);

program
  .command('panic')
  .description('Engage or clear the global kill switch (pause_all) to halt tool execution')
  .option('--resume', 'Clear the panic lock and allow tool execution to resume')
  .option('--reason <text>', 'Optional reason recorded in the panic lock')
  .action((options: { resume?: boolean; reason?: string }) => {
    const lockPath = PermissionGate.defaultPanicLockPath();
    if (options.resume) {
      if (fs.existsSync(lockPath)) {
        fs.unlinkSync(lockPath);
      }
      process.stdout.write(`Panic lock cleared (${lockPath}). Tool execution may resume.\n`);
      return;
    }

    fs.mkdirSync(path.dirname(lockPath), { recursive: true });
    const payload = JSON.stringify({
      pausedAt: new Date().toISOString(),
      reason: options.reason || 'Triggered via fam panic',
    });
    fs.writeFileSync(lockPath, payload, 'utf-8');
    process.stdout.write(`PANIC: Global pause_all engaged (${lockPath}). Run 'fam panic --resume' to clear.\n`);
  });

program
  .command('doctor')
  .description('Inspect and verify the local environment and dependencies')
  .option('--json', 'Output report in JSON format')
  .action(async (options: { json?: boolean }) => {
    try {
      const report = await runDoctor();
      if (options.json) {
        process.stdout.write(JSON.stringify(report, null, 2) + '\n');
      } else {
        process.stdout.write(formatDoctorTable(report) + '\n');
      }
      process.exit(report.allPassed ? 0 : 1);
    } catch (err) {
      process.stderr.write(`Doctor execution failed: ${err}\n`);
      process.exit(1);
    }
  });

program
  .command('replay <run>')
  .description('Replay a past agent run step-by-step from trace logs')
  .action(async (run: string) => {
    try {
      const traceFile = Tracer.findTraceFile(run);
      if (!traceFile) {
        process.stderr.write(`Error: Trace run '${run}' not found in ~/.fam/traces/\n`);
        process.exit(1);
      }
      const events = await Tracer.readTrace(traceFile);
      const lines = Tracer.renderReplay(events);
      for (const line of lines) {
        process.stdout.write(line + '\n');
      }
    } catch (err) {
      process.stderr.write(`Failed to replay trace: ${err instanceof Error ? err.message : String(err)}\n`);
      process.exit(1);
    }
  });

const traceCmd = program.command('trace').description('Inspect and analyze execution traces');

traceCmd
  .command('stats <run>')
  .description('Compute token, latency, and tool-use statistics from a trace run')
  .option('--json', 'Output stats in JSON format')
  .action(async (run: string, options: { json?: boolean }) => {
    try {
      const traceFile = Tracer.findTraceFile(run);
      if (!traceFile) {
        process.stderr.write(`Error: Trace run '${run}' not found in ~/.fam/traces/\n`);
        process.exit(1);
      }

      const events = await Tracer.readTrace(traceFile);
      const stats = Tracer.computeStats(events);

      if (options.json) {
        process.stdout.write(JSON.stringify(stats, null, 2) + '\n');
      } else {
        process.stdout.write(`Trace Statistics for Run: ${stats.runId}\n`);
        process.stdout.write(`- Duration: ${stats.durationMs}ms\n`);
        process.stdout.write(`- Total Steps: ${stats.steps}\n`);
        process.stdout.write(`- Total Tokens: ${stats.totalTokens}\n`);
        process.stdout.write(`- Models Used: ${stats.modelsUsed.join(', ') || 'none'}\n`);
        process.stdout.write(`- Tool Calls: ${stats.toolCallsCount}\n`);
        for (const [t, c] of Object.entries(stats.toolsUsed)) {
          process.stdout.write(`  • ${t}: ${c}\n`);
        }
        process.stdout.write(`- Errors: ${stats.errorsCount}\n`);
        process.stdout.write(`- Total Events: ${stats.eventsCount}\n`);
      }
    } catch (err) {
      process.stderr.write(`Failed to compute trace stats: ${err instanceof Error ? err.message : String(err)}\n`);
      process.exit(1);
    }
  });

program
  .command('eval')
  .description('Run evaluation suite against models and score performance')
  .option('--suite <name>', 'Suite filter (e.g. smoke)', 'smoke')
  .option('--task <id>', 'Run a specific task ID')
  .option('--provider <provider>', 'Provider mode (local | mistral)')
  .option('--model <model>', 'Model to evaluate (e.g. qwen3.5:4b or qwen2.5-coder:7b)')
  .option('--local-only', 'Enforce local-only execution (H1, always enabled in eval)', true)
  .option('--json', 'Output raw JSON report')
  .action(async (options: {
    suite?: string;
    task?: string;
    provider?: string;
    model?: string;
    localOnly?: boolean;
    json?: boolean;
  }) => {
    try {
      assertLocalOnlyMode(options.localOnly !== false, 'eval');
      if (options.provider && options.provider !== 'local') {
        throw new Error(`[H1] Eval mode only supports local Ollama models (got provider=${options.provider}).`);
      }
      installLocalOnlyNetworkGuard();
      const config = loadConfig();
      const modelId =
        options.model ||
        (program.opts()['model'] as string | undefined) ||
        config.general.defaultModel ||
        'qwen3.5:4b';
      if (isCloudProvider(parseModelRef(modelId).provider)) {
        throw new Error(`[H1] Cloud model '${modelId}' is forbidden in eval mode.`);
      }
      const adapter = createAdapter({ modelId, config, localOnly: true });

      let tasks = loadAllTasks();
      if (options.suite) {
        tasks = tasks.filter((t) => t.suite === options.suite);
      }
      if (options.task) {
        tasks = tasks.filter((t) => t.id === options.task);
      }

      if (tasks.length === 0) {
        process.stderr.write(`No eval tasks found matching criteria (suite: ${options.suite}, task: ${options.task})\n`);
        process.exit(1);
      }

      process.stdout.write(`Running ${tasks.length} eval task(s) on model '${modelId}'...\n`);
      const runner = new EvalRunner();
      const report = await runner.runSuite(tasks, adapter);
      const saved = saveEvalReport(report);

      if (options.json) {
        process.stdout.write(JSON.stringify(report, null, 2) + '\n');
      } else {
        process.stdout.write('\n' + formatMarkdownReport(report) + '\n');
        process.stdout.write(`\nSaved scoreboard:\n- JSON: ${saved.jsonPath}\n- Markdown: ${saved.mdPath}\n`);
      }

      process.exit(report.scorePercent >= 100 ? 0 : 1);
    } catch (err) {
      process.stderr.write(`Eval execution failed: ${err instanceof Error ? err.message : String(err)}\n`);
      process.exit(1);
    }
  });

registerMcpCommands(program);
registerMemoryCommands(program);
registerProviderCommands(program);
registerConfigCommands(program);
registerImproveCommands(program);

program
  .argument('[prompt]', 'One-shot prompt to execute')
  .option('--provider <mode>', 'Provider routing mode (local, mistral, auto)')
  .option('--model <model>', 'Force a specific model (e.g. qwen3.5:4b or mistral:mistral-small-latest)')
  .option('--role <role>', 'Role selection (assistant, coder, router)', 'assistant')
  .option('--system <system>', 'Replace role layer with custom system prompt')
  .option('--append-system <text>', 'Append custom instructions to the prompt')
  .option('--system-file <path>', 'Read system prompt override from file')
  .option('--local-only', 'Never use cloud providers (Gemini, Mistral) or external network models', false)
  .option('-y, --yes', 'Automatically approve all tool execution permissions', false)
  .option('--headless', 'Run fam in headless IPC bridge mode for TUI', false)
  .option('-p, --print <prompt>', 'Run headless one-shot prompt and print output')
  .option('--output-format <fmt>', 'Headless output format (text | json | stream-json)', 'text')
  .option('--answers <file>', 'JSON file with scripted answers for user.ask in headless mode')
  .option('--max-turns <n>', 'Maximum agent steps/turns in headless mode')
  .option('--allowed-tools <tools>', 'Comma-separated allowlist of tool names')
  .action(async (promptArg: string | undefined, options: {
    provider?: ProviderMode;
    model?: string;
    role?: 'assistant' | 'coder' | 'router';
    system?: string;
    appendSystem?: string;
    systemFile?: string;
    localOnly?: boolean;
    yes?: boolean;
    headless?: boolean;
    print?: string;
    outputFormat?: 'text' | 'json' | 'stream-json';
    answers?: string;
    maxTurns?: string;
    allowedTools?: string;
  }) => {
    try {
      if (options.localOnly) {
        installLocalOnlyNetworkGuard();
      }
      const config = loadConfig();
      if (options.provider) {
        config.routing.mode = options.localOnly ? 'local' : options.provider;
      }
      if (options.maxTurns) {
        const parsed = parseInt(options.maxTurns, 10);
        if (!Number.isNaN(parsed) && parsed > 0) {
          config.general.maxSteps = parsed;
        }
      }
      if (options.allowedTools) {
        config.policy.allow = options.allowedTools.split(',').map((s) => s.trim()).filter(Boolean);
      }

      const effectivePrompt = options.print || promptArg;

      let systemOverride = options.system;
      if (options.systemFile) {
        systemOverride = fs.readFileSync(options.systemFile, 'utf-8');
      }

      const sessionConfig = {
        config,
        initialModel: options.model,
        initialRole: options.role,
        localOnly: options.localOnly,
        systemOverride,
        appendSystem: options.appendSystem,
        initialPrompt: effectivePrompt,
      };

      if (options.headless) {
        await runHeadlessBridge(sessionConfig);
        return;
      }

      const isOneShot = Boolean(promptArg && promptArg.trim().length > 0);
      if (isOneShot) {
        let modelId = options.model;
        let role = options.role;

        if (!modelId) {
          const switchCtrl = new ProviderSwitchController(config, Boolean(options.localOnly));
          if (config.routing.mode === 'mistral' && !options.localOnly) {
            modelId = switchCtrl.resolveModelForRole(role === 'coder' ? 'coder' : 'assistant');
          } else {
            try {
              const router = new Router();
              const decision = await router.route(promptArg!, options.model);
              if ((!role || role === 'assistant') && decision.intent === 'coding') {
                role = 'coder';
              }
              if (decision.modelChain.length > 0) {
                let candidate = decision.modelChain[0];
                if (options.localOnly && candidate && isCloudProvider(parseModelRef(candidate).provider)) {
                  const local = decision.modelChain.find((m) => !isCloudProvider(parseModelRef(m).provider));
                  if (local) candidate = local;
                }
                if (candidate) {
                  modelId = candidate;
                }
              }
            } catch {
              // graceful fallback
            }
          }
        }

        modelId = modelId || config.general.defaultModel || 'qwen3.5:4b';
        role = role || 'assistant';

        const adapter = createAdapter({
          modelId,
          config,
          localOnly: options.localOnly,
        });
        const profile = config.models.models[modelId];
        const tier = (profile as unknown as { tier?: string })?.tier || (modelId.includes('gemini') ? 'full' : modelId.includes('1.5b') ? 'min' : 'medium');

        let tools = undefined;
        let toolHandlers = undefined;
        let mcpHost: McpHost | undefined;

        if (config.servers?.servers) {
          try {
            mcpHost = new McpHost({
              servers: config.servers.servers,
            });
            await mcpHost.initAutoStartServers();
            tools = await mcpHost.getTools(true);
            toolHandlers = await mcpHost.getToolHandlers();
          } catch (err) {
            process.stderr.write(`Warning: Failed to initialize MCP servers: ${err instanceof Error ? err.message : String(err)}\n`);
          }
        }

        const memoryService = new MemoryService();
        const permissionGate = new PermissionGate();
        if (options.yes) {
          permissionGate.grantSession('*');
        }

        const onPermissionRequired = async (
          toolCall: { name: string; args: Record<string, unknown> },
          check: { tier: number; reason?: string },
        ): Promise<boolean> => {
          if (options.yes) return true;
          if (process.stdin.isTTY) {
            process.stderr.write(
              `\n[PERMISSION] Tool '${toolCall.name}' (Tier ${check.tier}) requires approval.\n` +
                `Reason: ${check.reason || 'Protected operation'}\n` +
                `Allow execution? [y/N]: `,
            );
            try {
              const buf = Buffer.alloc(16);
              const bytesRead = fs.readSync(process.stdin.fd, buf, 0, 16, null);
              const answer = buf.toString('utf-8', 0, bytesRead).trim().toLowerCase();
              return answer === 'y' || answer === 'yes';
            } catch {
              return false;
            }
          }
          return false;
        };

        const loop = new AgentLoop({
          adapter,
          tracer: new Tracer(),
          memoryService,
          permissionGate,
          onPermissionRequired,
          role,
          tier: tier as 'full' | 'medium' | 'min',
          userGlobalPrompt: systemOverride,
          projectPrompt: options.appendSystem,
          tools,
          toolHandlers,
        });

        for await (const event of loop.run([{ role: 'user', content: promptArg! }])) {
          if (event.type === 'chunk') {
            process.stdout.write(event.delta);
          } else if (event.type === 'tool_call') {
            process.stderr.write(`[tool: ${event.toolCall.name}]\n`);
          } else if (event.type === 'state_change') {
            // Optional state change logging
          } else if (event.type === 'finish') {
            process.stdout.write('\n');
          }
        }
        if (mcpHost) {
          await mcpHost.shutdown();
        }
        process.exit(0);
      }

      // Interactive mode: launch Rust Ratatui TUI!
      await launchRatatuiTui(sessionConfig);
    } catch (err) {
      process.stderr.write(`Execution failed: ${err instanceof Error ? err.message : String(err)}\n`);
      process.exit(1);
    }
  });

program.parse(process.argv);
