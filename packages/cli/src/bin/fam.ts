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
import { VERSION, type ProviderId, type ProviderMode } from '@fam/shared';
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
import { listServers, testServer, saveServerConfig, removeServerConfig } from '../mcp/index.js';
import { loadAllTasks, EvalRunner, saveEvalReport, formatMarkdownReport } from '@fam/evals';
import { createAdapter, buildProviderRegistry, launchRatatuiTui, runHeadlessBridge } from '../ui/index.js';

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

const mcpCmd = program.command('mcp').description('Manage and inspect configured MCP servers');

mcpCmd
  .command('list')
  .description('List configured MCP servers and their transport status')
  .option('--json', 'Output list in JSON format')
  .action((options: { json?: boolean }) => {
    try {
      const config = loadConfig();
      const servers = listServers(config);
      if (options.json) {
        process.stdout.write(JSON.stringify(servers, null, 2) + '\n');
      } else {
        process.stdout.write('Configured MCP Servers:\n');
        process.stdout.write(`${'NAME'.padEnd(16)} | ${'TRANSPORT'.padEnd(10)} | ${'AUTOSTART'.padEnd(10)} | COMMAND/URL\n`);
        process.stdout.write('-'.repeat(70) + '\n');
        for (const s of servers) {
          const autoStr = s.autoStart ? 'yes' : 'no';
          process.stdout.write(
            `${s.name.padEnd(16)} | ${s.transport.padEnd(10)} | ${autoStr.padEnd(10)} | ${s.commandOrUrl}\n`,
          );
        }
      }
    } catch (err) {
      process.stderr.write(`Failed to list MCP servers: ${err}\n`);
      process.exit(1);
    }
  });

mcpCmd
  .command('test <name>')
  .description('Connect to an MCP server, query its tools, and test responsiveness')
  .action(async (name: string) => {
    try {
      const config = loadConfig();
      process.stdout.write(`Testing MCP server '${name}'...\n`);
      const res = await testServer(name, config);
      if (res.success) {
        process.stdout.write(`✓ Server '${name}' responded in ${res.durationMs}ms\n`);
        process.stdout.write(`  Found ${res.toolCount} tool(s): ${res.tools.join(', ')}\n`);
      } else {
        process.stderr.write(`✖ Server '${name}' test failed: ${res.error}\n`);
        process.exit(1);
      }
    } catch (err) {
      process.stderr.write(`Failed to test MCP server: ${err}\n`);
      process.exit(1);
    }
  });

mcpCmd
  .command('add <name> [command] [args...]')
  .description('Register a new MCP server configuration')
  .option('--transport <type>', 'Transport type (stdio or http)', 'stdio')
  .option('--url <url>', 'URL for http transport')
  .option('--auto-start', 'Automatically start server at harness initialization', false)
  .action((name: string, command: string | undefined, args: string[], options: {
    transport?: 'stdio' | 'http';
    url?: string;
    autoStart?: boolean;
  }) => {
    try {
      saveServerConfig(name, {
        transport: options.transport,
        command,
        args,
        url: options.url,
        autoStart: options.autoStart,
        enabled: true,
      });
      process.stdout.write(`Added MCP server '${name}' to ~/.fam/servers.toml\n`);
    } catch (err) {
      process.stderr.write(`Failed to add MCP server: ${err}\n`);
      process.exit(1);
    }
  });

mcpCmd
  .command('remove <name>')
  .description('Remove an MCP server configuration')
  .action((name: string) => {
    try {
      const removed = removeServerConfig(name);
      if (removed) {
        process.stdout.write(`Removed MCP server '${name}' from ~/.fam/servers.toml\n`);
      } else {
        process.stdout.write(`Server '${name}' not found in ~/.fam/servers.toml\n`);
      }
    } catch (err) {
      process.stderr.write(`Failed to remove MCP server: ${err}\n`);
      process.exit(1);
    }
  });

const memoryCmd = program.command('memory').description('Inspect and manage persistent long-term memory');

memoryCmd
  .command('list')
  .description('List stored memories')
  .option('--project', 'Show only current project memories')
  .action((options: { project?: boolean }) => {
    try {
      const memService = new MemoryService();
      const items = memService.list(options.project ? { scope: memService.getProjectScope() } : {});
      if (items.length === 0) {
        process.stdout.write('No memories found.\n');
        return;
      }
      for (const item of items) {
        process.stdout.write(`- [${item.id}] (${item.kind}, ${item.scope}, ${item.privacy}): ${item.text}\n`);
      }
    } catch (err) {
      process.stderr.write(`Failed to list memories: ${err}\n`);
      process.exit(1);
    }
  });

memoryCmd
  .command('search <query>')
  .description('Search stored memories using vector similarity')
  .action(async (query: string) => {
    try {
      const memService = new MemoryService();
      const results = await memService.retrieve(query, { limit: 10 });
      if (results.length === 0) {
        process.stdout.write(`No memories matched query "${query}".\n`);
        return;
      }
      process.stdout.write(`Found ${results.length} relevant memories:\n`);
      for (const r of results) {
        process.stdout.write(`- (score: ${r.finalScore.toFixed(3)}) [${r.memory.id}]: ${r.memory.text}\n`);
      }
    } catch (err) {
      process.stderr.write(`Failed to search memories: ${err}\n`);
      process.exit(1);
    }
  });

memoryCmd
  .command('forget <id>')
  .description('Delete a specific memory by its ID')
  .action((id: string) => {
    try {
      const memService = new MemoryService();
      const deleted = memService.forget(id);
      if (deleted) {
        process.stdout.write(`Deleted memory '${id}'.\n`);
      } else {
        process.stdout.write(`Memory '${id}' not found.\n`);
      }
    } catch (err) {
      process.stderr.write(`Failed to delete memory: ${err}\n`);
      process.exit(1);
    }
  });

memoryCmd
  .command('wipe')
  .description('Wipe all stored memories and sessions from ~/.fam/db/memory.sqlite')
  .action(() => {
    try {
      const memService = new MemoryService();
      memService.wipe();
      process.stdout.write('Wiped all memories and session records.\n');
    } catch (err) {
      process.stderr.write(`Failed to wipe memory: ${err}\n`);
      process.exit(1);
    }
  });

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
  .option('--model <model>', 'Specific model to test')
  .action(async (providerArg: string, options: { model?: string }) => {
    const config = loadConfig();
    const registry = buildProviderRegistry(config);
    const id = providerArg as ProviderId;
    const provider = registry.get(id);
    if (!provider) {
      process.stderr.write(`Unknown provider '${providerArg}'. Expected: ollama, gemini, mistral.\n`);
      process.exit(1);
    }

    const health = await provider.health(options.model);
    console.log(`Health [${id}]: ok=${health.ok} reachable=${health.reachable}${health.error ? ` error=${health.error}` : ''}`);
    if (!health.ok) {
      process.exit(1);
    }

    const targetModel =
      options.model ||
      (id === 'mistral'
        ? config.routing.mistral?.assistant || 'mistral-small-latest'
        : id === 'gemini'
          ? 'gemini-2.5-flash'
          : config.general.defaultModel.replace(/^ollama:/, ''));

    const cleanModel = targetModel.replace(/^(ollama|gemini|mistral):/, '');
    process.stdout.write(`Testing 1-token chat on ${id}:${cleanModel}... `);
    let out = '';
    for await (const chunk of provider.chat({
      model: cleanModel,
      messages: [{ role: 'user', content: 'Reply with OK.' }],
      maxTokens: 8,
    })) {
      out += chunk.delta;
    }
    console.log(`passed (${JSON.stringify(out.trim())})`);
  });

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
  }) => {
    try {
      if (options.localOnly) {
        installLocalOnlyNetworkGuard();
      }
      const config = loadConfig();
      if (options.provider) {
        config.routing.mode = options.localOnly ? 'local' : options.provider;
      }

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
        initialPrompt: promptArg,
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
