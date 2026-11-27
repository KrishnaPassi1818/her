import fs from 'node:fs';
import path from 'node:path';
import {
  AgentLoop,
  PermissionGate,
  ContextManager,
  ToolValidator,
  MemoryService,
  MemoryDatabase,
  repairToolName,
  shouldTriggerHandoff,
  buildDeterministicSnapshot,
} from '../packages/core/src/index.js';
import type {
  ModelAdapter,
  ChatRequest,
  ChatChunk,
  ToolDescriptor,
  Message,
} from '../packages/shared/src/types/index.js';

const OUT_DIR = path.resolve('tests/oracle/golden');

interface ScenarioDef {
  id: string;
  slug: string;
  description: string;
  prompt: string;
  role?: 'assistant' | 'coder' | 'router';
  tier?: 'full' | 'medium' | 'min';
  run: () => Promise<Record<string, unknown>[]>;
}

function makeAdapter(
  id: string,
  turns: Array<(req: ChatRequest, turnIdx: number) => ChatChunk>,
): ModelAdapter {
  let turn = 0;
  return {
    id,
    caps: {
      tools: true,
      parallelTools: true,
      vision: false,
      jsonSchemaFormat: true,
      maxCtx: 8192,
    },
    async *chat(req: ChatRequest): AsyncIterable<ChatChunk> {
      const idx = turn++;
      const fn = turns[Math.min(idx, turns.length - 1)];
      yield fn(req, idx);
    },
    countTokens: (msgs: Message[]) =>
      msgs.reduce((acc, m) => acc + Math.ceil((m.content?.length ?? 0) / 4) + 4, 0),
  };
}

function mkTool(
  name: string,
  alias: string,
  tier: 0 | 1 | 2 | 3 | 4,
  readOnly: boolean,
  required: string[] = [],
  properties: Record<string, unknown> = {},
): ToolDescriptor {
  return {
    name,
    alias,
    description: `Oracle tool ${name}`,
    tier,
    category: name.split('.')[0] || 'general',
    timeoutMs: 5000,
    annotations: { readOnlyHint: readOnly, destructiveHint: tier >= 4 },
    inputSchema: { type: 'object', properties, required },
  };
}

async function runLoopScenario(
  adapter: ModelAdapter,
  prompt: string,
  opts: {
    role?: 'assistant' | 'coder' | 'router';
    tier?: 'full' | 'medium' | 'min';
    tools?: ToolDescriptor[];
    toolHandlers?: Record<
      string,
      (args: Record<string, unknown>) => Promise<{ content: string; isError?: boolean }>
    >;
    permissionGate?: PermissionGate;
    onPermissionRequired?: (tc: unknown, check: unknown) => Promise<boolean>;
    maxSteps?: number;
    maxTokens?: number;
    repetitionThreshold?: number;
    contextManager?: ContextManager;
    memoryService?: MemoryService;
  } = {},
): Promise<Record<string, unknown>[]> {
  const loop = new AgentLoop({
    adapter,
    role: opts.role ?? 'assistant',
    tier: opts.tier ?? 'medium',
    tools: opts.tools,
    toolHandlers: opts.toolHandlers,
    permissionGate: opts.permissionGate,
    onPermissionRequired: opts.onPermissionRequired,
    maxSteps: opts.maxSteps ?? 10,
    maxTokens: opts.maxTokens,
    repetitionThreshold: opts.repetitionThreshold,
    contextManager: opts.contextManager,
    memoryService: opts.memoryService,
  });

  const records: Record<string, unknown>[] = [];
  try {
    for await (const ev of loop.run([{ role: 'user', content: prompt }])) {
      records.push({ kind: 'event', ...ev });
    }
  } catch (err) {
    records.push({
      kind: 'thrown_error',
      name: err instanceof Error ? err.name : 'Error',
      message: err instanceof Error ? err.message : String(err),
    });
  }
  return records;
}

const scenarios: ScenarioDef[] = [
  {
    id: '01',
    slug: 'simple-text-response',
    description: 'Single-turn assistant text response with no tool calls',
    prompt: 'Say hello in one sentence.',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: 'Hello! Ready to help.', usage: { promptTokens: 40, completionTokens: 6 } }),
        ]),
        'Say hello in one sentence.',
      ),
  },
  {
    id: '02',
    slug: 'multi-turn-context',
    description: 'Two-step tool + final answer preserving context',
    prompt: 'Echo alpha then summarize.',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: 'Calling echo.',
            toolCalls: [{ id: 'c1', name: 'echo', args: { text: 'alpha' } }],
            usage: { promptTokens: 50, completionTokens: 12 },
          }),
          (req) => ({
            delta: `Summary: ${req.messages.length} messages in context.`,
            usage: { promptTokens: 90, completionTokens: 10 },
          }),
        ]),
        'Echo alpha then summarize.',
      ),
  },
  {
    id: '03',
    slug: 'builtin-echo',
    description: 'Built-in echo tool execution',
    prompt: 'Echo "rust-parity"',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [{ id: 'c1', name: 'echo', args: { text: 'rust-parity' } }],
          }),
          () => ({ delta: 'Echoed rust-parity.' }),
        ]),
        'Echo "rust-parity"',
      ),
  },
  {
    id: '04',
    slug: 'builtin-current-time',
    description: 'Built-in current_time tool execution',
    prompt: 'What is the current time?',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'current_time', args: {} }] }),
          () => ({ delta: 'Checked current time.' }),
        ]),
        'What is the current time?',
      ),
  },
  {
    id: '05',
    slug: 'memory-remember-todo-scratch',
    description: 'Working memory tools: remember, todo, scratch',
    prompt: 'Save a fact, add a todo, and write a scratch note.',
    run: async () => {
      const db = new MemoryDatabase({ inMemory: true });
      const mem = new MemoryService({ db });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [
              { id: 'c1', name: 'remember', args: { kind: 'semantic', text: 'Port to Rust', scope: 'project' } },
              { id: 'c2', name: 'todo', args: { action: 'add', text: 'Write P0 oracle' } },
              { id: 'c3', name: 'scratch', args: { action: 'set', key: 'phase', value: 'P0' } },
            ],
          }),
          () => ({ delta: 'Saved memory, todo, and scratch.' }),
        ]),
        'Save a fact, add a todo, and write a scratch note.',
        { memoryService: mem },
      );
    },
  },
  {
    id: '06',
    slug: 'find-tools-metaswap',
    description: 'find_tools meta-tool discovery',
    prompt: 'Find tools related to echo',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'find_tools', args: { query: 'echo' } }] }),
          () => ({ delta: 'Found echo tool.' }),
        ]),
        'Find tools related to echo',
      ),
  },
  {
    id: '07',
    slug: 'blob-offload-large-output',
    description: 'Large tool output offloaded and inspected via ContextManager',
    prompt: 'Read huge output',
    run: async () => {
      const cm = new ContextManager({ maxCtx: 4096, reserveTokens: 512 });
      const bigTool = mkTool('fs.big', 'fs_big', 0, true);
      const bigPayload = 'line\n'.repeat(2500);
      const events = await runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'fs_big', args: {} }] }),
          () => ({ delta: 'Processed large output.' }),
        ]),
        'Read huge output',
        {
          contextManager: cm,
          tools: [bigTool],
          toolHandlers: { fs_big: async () => ({ content: bigPayload }) },
        },
      );
      events.push({ kind: 'context_snapshot', stats: cm.getStats?.() ?? { maxCtx: 4096 } });
      return events;
    },
  },
  {
    id: '08',
    slug: 'parallel-readonly-batch',
    description: 'Multiple Tier-0 read-only tools execute in one batch',
    prompt: 'Read a.txt and b.txt',
    run: () => {
      const t = mkTool('fs.read_file', 'fs_read_file', 0, true, ['path'], { path: { type: 'string' } });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [
              { id: 'c1', name: 'fs_read_file', args: { path: 'a.txt' } },
              { id: 'c2', name: 'fs_read_file', args: { path: 'b.txt' } },
            ],
          }),
          () => ({ delta: 'Read both files.' }),
        ]),
        'Read a.txt and b.txt',
        {
          tools: [t],
          toolHandlers: { fs_read_file: async (a) => ({ content: `contents:${String(a.path)}` }) },
        },
      );
    },
  },
  {
    id: '09',
    slug: 'serial-write-batch',
    description: 'Multiple Tier-1 write tools serialize cleanly',
    prompt: 'Write x.txt and y.txt',
    run: () => {
      const t = mkTool('fs.write_file', 'fs_write_file', 1, false, ['path', 'content'], {
        path: { type: 'string' },
        content: { type: 'string' },
      });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [
              { id: 'c1', name: 'fs_write_file', args: { path: 'x.txt', content: '1' } },
              { id: 'c2', name: 'fs_write_file', args: { path: 'y.txt', content: '2' } },
            ],
          }),
          () => ({ delta: 'Wrote both files.' }),
        ]),
        'Write x.txt and y.txt',
        {
          tools: [t],
          toolHandlers: { fs_write_file: async (a) => ({ content: `wrote:${String(a.path)}` }) },
          permissionGate: new PermissionGate({ allow: ['fs_write_file'] }),
        },
      );
    },
  },
  {
    id: '10',
    slug: 'mixed-read-write-batch',
    description: 'Mixed read and write tools in one turn',
    prompt: 'Read a.txt and write b.txt',
    run: () => {
      const r = mkTool('fs.read_file', 'fs_read_file', 0, true, ['path'], { path: { type: 'string' } });
      const w = mkTool('fs.write_file', 'fs_write_file', 1, false, ['path', 'content'], {
        path: { type: 'string' },
        content: { type: 'string' },
      });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [
              { id: 'c1', name: 'fs_read_file', args: { path: 'a.txt' } },
              { id: 'c2', name: 'fs_write_file', args: { path: 'b.txt', content: 'ok' } },
            ],
          }),
          () => ({ delta: 'Mixed batch done.' }),
        ]),
        'Read a.txt and write b.txt',
        {
          tools: [r, w],
          toolHandlers: {
            fs_read_file: async () => ({ content: 'a-data' }),
            fs_write_file: async () => ({ content: 'b-written' }),
          },
          permissionGate: new PermissionGate({ allow: ['fs_read_file', 'fs_write_file'] }),
        },
      );
    },
  },
  {
    id: '11',
    slug: 'tool-arg-repair-coercion',
    description: 'ToolValidator repairs stringified numbers and double-encoded JSON',
    prompt: 'Repair args',
    run: async () => {
      const validator = new ToolValidator();
      const desc = mkTool('fs.read_file', 'fs_read_file', 0, true, ['path'], {
        path: { type: 'string' },
        start: { type: 'number' },
        opts: { type: 'object' },
      });
      const repaired = validator.repairArguments(
        { path: 'a.ts', start: '10', opts: '{"raw":true}' },
        desc,
      );
      const valid = validator.validateAndCoerce(desc, repaired);
      return [{ kind: 'repair_result', repaired, valid }];
    },
  },
  {
    id: '12',
    slug: 'tool-name-repair',
    description: 'repairToolName normalizes dot names and Levenshtein typos',
    prompt: 'Repair tool names',
    run: async () => {
      const available = ['fs_read_file', 'fs_write_file', 'git_status', 'echo'];
      return [
        { kind: 'name_repair', input: 'fs.read_file', output: repairToolName('fs.read_file', available) },
        { kind: 'name_repair', input: 'fs_read_fil', output: repairToolName('fs_read_fil', available) },
        { kind: 'name_repair', input: 'git.status', output: repairToolName('git.status', available) },
      ];
    },
  },
  {
    id: '13',
    slug: 'tool-validation-error',
    description: 'Missing required argument produces structured validation error',
    prompt: 'Call fs_read_file without path',
    run: () => {
      const r = mkTool('fs.read_file', 'fs_read_file', 0, true, ['path'], { path: { type: 'string' } });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'fs_read_file', args: {} }] }),
          () => ({ delta: 'Handled missing path.' }),
        ]),
        'Call fs_read_file without path',
        { tools: [r], toolHandlers: { fs_read_file: async () => ({ content: 'unreachable' }) } },
      );
    },
  },
  {
    id: '14',
    slug: 'tool-execution-error-recovery',
    description: 'Tool returns isError=true and assistant recovers on next turn',
    prompt: 'Read missing.txt',
    run: () => {
      const r = mkTool('fs.read_file', 'fs_read_file', 0, true, ['path'], { path: { type: 'string' } });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'fs_read_file', args: { path: 'missing.txt' } }] }),
          () => ({ delta: 'File missing.txt was not found.' }),
        ]),
        'Read missing.txt',
        {
          tools: [r],
          toolHandlers: { fs_read_file: async () => ({ content: 'ENOENT: missing.txt', isError: true }) },
        },
      );
    },
  },
  {
    id: '15',
    slug: 'permission-tier0-auto',
    description: 'Tier 0 read-only tool auto-approved without prompt',
    prompt: 'Check tier 0',
    run: async () => {
      const gate = new PermissionGate({});
      const res = gate.check('fs_list_dir', 0, { path: '.' });
      return [{ kind: 'permission_decision', tier: 0, result: res }];
    },
  },
  {
    id: '16',
    slug: 'permission-tier1-workspace-write',
    description: 'Tier 1 workspace write policy check',
    prompt: 'Check tier 1',
    run: async () => {
      const gate = new PermissionGate({});
      const res = gate.check('fs_write_file', 1, { path: 'src/app.ts' });
      return [{ kind: 'permission_decision', tier: 1, result: res }];
    },
  },
  {
    id: '17',
    slug: 'permission-tier2-approved',
    description: 'Tier 2 tool prompts user and proceeds when approved',
    prompt: 'Trash temp.txt',
    run: () => {
      const t = mkTool('fs.trash', 'fs_trash', 2, false, ['path'], { path: { type: 'string' } });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'fs_trash', args: { path: 'temp.txt' } }] }),
          () => ({ delta: 'Trashed temp.txt.' }),
        ]),
        'Trash temp.txt',
        {
          tools: [t],
          toolHandlers: { fs_trash: async () => ({ content: 'trashed:temp.txt' }) },
          onPermissionRequired: async () => true,
        },
      );
    },
  },
  {
    id: '18',
    slug: 'permission-tier2-denied',
    description: 'Tier 2 tool blocked when user denies approval',
    prompt: 'Trash important.txt',
    run: () => {
      const t = mkTool('fs.trash', 'fs_trash', 2, false, ['path'], { path: { type: 'string' } });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'fs_trash', args: { path: 'important.txt' } }] }),
          () => ({ delta: 'Understood, aborted trash.' }),
        ]),
        'Trash important.txt',
        {
          tools: [t],
          toolHandlers: { fs_trash: async () => ({ content: 'should-not-run' }) },
          onPermissionRequired: async () => false,
        },
      );
    },
  },
  {
    id: '19',
    slug: 'permission-tier3-shell',
    description: 'Tier 3 shell command requires approval unless allowlisted',
    prompt: 'Run echo hi',
    run: async () => {
      const gate = new PermissionGate({ commandPrefixAllowlist: ['git status'] });
      return [
        { kind: 'permission_decision', command: 'git status', result: gate.check('sandbox_run_command', 3, { command: 'git status' }) },
        { kind: 'permission_decision', command: 'rm -rf /tmp/x', result: gate.check('sandbox_run_command', 3, { command: 'rm -rf /tmp/x' }) },
      ];
    },
  },
  {
    id: '20',
    slug: 'permission-tier4-admin-no-autoapprove',
    description: 'Tier 4 admin tool is never auto-approved even with wildcard session grant',
    prompt: 'Admin check',
    run: async () => {
      const gate = new PermissionGate({});
      gate.grantSession('*');
      return [{ kind: 'permission_decision', result: gate.check('admin_service_restart', 4, { service: 'nginx' }) }];
    },
  },
  {
    id: '21',
    slug: 'policy-deny-overrides-allow',
    description: 'Explicit deny glob overrides allow glob',
    prompt: 'Deny override test',
    run: async () => {
      const gate = new PermissionGate({ allow: ['fs_*'], deny: ['fs_trash'] });
      return [{ kind: 'permission_decision', result: gate.check('fs_trash', 2, { path: 'a' }) }];
    },
  },
  {
    id: '22',
    slug: 'panic-lock-blocks-tools',
    description: 'Global pause_all kill switch blocks tool execution',
    prompt: 'Panic lock test',
    run: async () => {
      const gate = new PermissionGate({ allow: ['echo'] });
      gate.setPauseAll(true, 'Oracle panic lock test');
      return [{ kind: 'permission_decision', paused: true, result: gate.check('echo', 0, { text: 'hi' }) }];
    },
  },
  {
    id: '23',
    slug: 'privacy-gate-local-only-path',
    description: 'Privacy gate flags .env as local_only',
    prompt: 'Check .env privacy',
    run: async () => {
      const { PrivacyGate } = await import('../packages/core/src/privacy/index.js');
      const pg = new PrivacyGate({
        localOnlyPaths: ['**/.env*'],
        secretRegexes: ['(?:ghp_[0-9a-zA-Z]{36})'],
        failClosed: true,
      });
      return [
        { kind: 'privacy_check', path: '.env', localOnly: pg.isLocalOnlyPath('.env') },
        { kind: 'privacy_check', path: 'src/index.ts', localOnly: pg.isLocalOnlyPath('src/index.ts') },
      ];
    },
  },
  {
    id: '24',
    slug: 'privacy-gate-secret-redaction',
    description: 'Privacy gate detects/redacts API tokens',
    prompt: 'Check secret detection',
    run: async () => {
      const { redactSecrets } = await import('../packages/shared/src/logger/index.js');
      const sample = 'token=ghp_1234567890abcdef1234567890abcdef1234';
      return [{ kind: 'redaction', input: sample, output: redactSecrets(sample) }];
    },
  },
  {
    id: '25',
    slug: 'taint-propagation',
    description: 'Tainted tool output marks PermissionGate tainted',
    prompt: 'Taint test',
    run: async () => {
      const gate = new PermissionGate({});
      gate.setTainted(true);
      return [{ kind: 'taint_state', isTainted: gate.isTainted() }];
    },
  },
  {
    id: '26',
    slug: 'loop-repeat-detection',
    description: 'Identical repeated tool calls trigger LoopDetected',
    prompt: 'Loop forever',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'echo', args: { text: 'same' } }] }),
          () => ({ delta: '', toolCalls: [{ id: 'c2', name: 'echo', args: { text: 'same' } }] }),
          () => ({ delta: '', toolCalls: [{ id: 'c3', name: 'echo', args: { text: 'same' } }] }),
          () => ({ delta: '', toolCalls: [{ id: 'c4', name: 'echo', args: { text: 'same' } }] }),
        ]),
        'Loop forever',
        { repetitionThreshold: 3, maxSteps: 10 },
      ),
  },
  {
    id: '27',
    slug: 'budget-max-steps',
    description: 'Exceeding maxSteps throws BudgetExceeded',
    prompt: 'Step limit test',
    run: () => {
      let n = 0;
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: `c${++n}`, name: 'echo', args: { text: `v${n}` } }] }),
        ]),
        'Step limit test',
        { maxSteps: 2 },
      );
    },
  },
  {
    id: '28',
    slug: 'budget-max-tokens',
    description: 'Exceeding maxTokens throws BudgetExceeded',
    prompt: 'Token limit test',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [{ id: 'c1', name: 'echo', args: { text: 'a' } }],
            usage: { promptTokens: 5000, completionTokens: 500 },
          }),
          () => ({ delta: 'unreachable' }),
        ]),
        'Token limit test',
        { maxTokens: 1000 },
      ),
  },
  {
    id: '29',
    slug: 'context-truncation-budget',
    description: 'ContextManager fits messages within num_ctx',
    prompt: 'Context truncation',
    run: async () => {
      const cm = new ContextManager({ maxCtx: 512, reserveTokens: 128 });
      const msgs: Message[] = [
        { role: 'system', content: 'System rules.' },
        ...Array.from({ length: 12 }, (_, i) => ({
          role: (i % 2 === 0 ? 'user' : 'assistant') as 'user' | 'assistant',
          content: `Turn ${i}: ` + 'word '.repeat(30),
        })),
      ];
      const prepared = await cm.prepareContext('System rules.', [], msgs.slice(1));
      return [
        {
          kind: 'context_snapshot',
          inputCount: msgs.length,
          outputCount: prepared.messages.length,
          appliedStrategies: prepared.appliedStrategies,
        },
      ];
    },
  },
  {
    id: '30',
    slug: 'context-handoff-packet',
    description: 'Deterministic HandoffPacket generation at 70% context',
    prompt: 'Handoff test',
    run: async () => {
      const triggered = shouldTriggerHandoff(5800, 8192);
      const pkt = buildDeterministicSnapshot({
        messages: [
          { role: 'user', content: 'Fix auth.ts bug' },
          { role: 'assistant', content: 'Inspecting auth.ts' },
        ],
        goal: 'Fix auth.ts bug',
        generation: 1,
      });
      return [{ kind: 'handoff', triggered, packet: pkt }];
    },
  },
  {
    id: '31',
    slug: 'fs-edit-flow',
    description: 'Filesystem read -> apply_edit -> read flow',
    prompt: 'Update greeting in hello.ts',
    run: () => {
      const read = mkTool('fs.read_file', 'fs_read_file', 0, true, ['path'], { path: { type: 'string' } });
      const edit = mkTool('fs.apply_edit', 'fs_apply_edit', 1, false, ['path', 'edits'], {
        path: { type: 'string' },
        edits: { type: 'array' },
      });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'fs_read_file', args: { path: 'hello.ts' } }] }),
          () => ({
            delta: '',
            toolCalls: [{ id: 'c2', name: 'fs_apply_edit', args: { path: 'hello.ts', edits: [{ old: 'hi', new: 'hello' }] } }],
          }),
          () => ({ delta: 'Updated hello.ts.' }),
        ]),
        'Update greeting in hello.ts',
        {
          tools: [read, edit],
          toolHandlers: {
            fs_read_file: async () => ({ content: 'export const msg = "hi";' }),
            fs_apply_edit: async () => ({ content: 'Applied 1 edit to hello.ts' }),
          },
          permissionGate: new PermissionGate({ allow: ['fs_read_file', 'fs_apply_edit'] }),
        },
      );
    },
  },
  {
    id: '32',
    slug: 'sandbox-run-command',
    description: 'Sandbox command execution and non-zero exit handling',
    prompt: 'Run cargo test',
    run: () => {
      const run = mkTool('sandbox.run_command', 'sandbox_run_command', 3, false, ['command'], {
        command: { type: 'string' },
      });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'sandbox_run_command', args: { command: 'cargo test' } }] }),
          () => ({ delta: 'Tests passed.' }),
        ]),
        'Run cargo test',
        {
          tools: [run],
          toolHandlers: { sandbox_run_command: async () => ({ content: 'test result: ok. 12 passed; 0 failed' }) },
          permissionGate: new PermissionGate({ allow: ['sandbox_run_command'] }),
        },
      );
    },
  },
  {
    id: '33',
    slug: 'git-status-diff-blocked-push',
    description: 'Git status/diff succeeds; remote push blocked per D5',
    prompt: 'Check git status',
    run: () => {
      const st = mkTool('git.status', 'git_status', 0, true);
      const push = mkTool('git.push', 'git_push', 4, false);
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'git_status', args: {} }] }),
          () => ({ delta: '', toolCalls: [{ id: 'c2', name: 'git_push', args: {} }] }),
          () => ({ delta: 'Working tree clean; push is disabled.' }),
        ]),
        'Check git status',
        {
          tools: [st, push],
          toolHandlers: {
            git_status: async () => ({ content: 'On branch main\nnothing to commit' }),
            git_push: async () => ({ content: 'Remote git operations are disabled (D5)', isError: true }),
          },
          permissionGate: new PermissionGate({ allow: ['git_status'], deny: ['git_push'] }),
        },
      );
    },
  },
  {
    id: '34',
    slug: 'code-test-run-digest',
    description: 'Code server test_run structured failure digest',
    prompt: 'Run tests and diagnose',
    run: () => {
      const tr = mkTool('code.test_run', 'code_test_run', 0, true);
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({ delta: '', toolCalls: [{ id: 'c1', name: 'code_test_run', args: {} }] }),
          () => ({ delta: '1 test failed in math.test.ts:12.' }),
        ]),
        'Run tests and diagnose',
        {
          tools: [tr],
          toolHandlers: {
            code_test_run: async () => ({
              content: JSON.stringify({ passed: 4, failed: 1, failures: ['math.test.ts:12 expected 4 got 5'] }),
            }),
          },
        },
      );
    },
  },
  {
    id: '35',
    slug: 'web-fetch-untrusted',
    description: 'Web fetch wraps content as untrusted data',
    prompt: 'Fetch http://localhost:3000/page',
    run: () => {
      const wf = mkTool('web.fetch_markdown', 'web_fetch_markdown', 0, true, ['url'], { url: { type: 'string' } });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [{ id: 'c1', name: 'web_fetch_markdown', args: { url: 'http://localhost:3000/page' } }],
          }),
          () => ({ delta: 'Summarized local page.' }),
        ]),
        'Fetch http://localhost:3000/page',
        {
          tools: [wf],
          toolHandlers: {
            web_fetch_markdown: async () => ({
              content: '<untrusted_web_content>Hello World</untrusted_web_content>',
            }),
          },
        },
      );
    },
  },
  {
    id: '36',
    slug: 'office-xlsx-describe',
    description: 'Office xlsx_describe + xlsx_read_range flow',
    prompt: 'Inspect budget.xlsx',
    run: () => {
      const desc = mkTool('office.xlsx_describe', 'office_xlsx_describe', 0, true, ['path'], {
        path: { type: 'string' },
      });
      return runLoopScenario(
        makeAdapter('mock:qwen3.5:4b', [
          () => ({
            delta: '',
            toolCalls: [{ id: 'c1', name: 'office_xlsx_describe', args: { path: 'budget.xlsx' } }],
          }),
          () => ({ delta: 'budget.xlsx has 1 sheet: Summary (10x4).' }),
        ]),
        'Inspect budget.xlsx',
        {
          tools: [desc],
          toolHandlers: {
            office_xlsx_describe: async () => ({ content: '{"sheets":[{"name":"Summary","rows":10,"cols":4}]}' }),
          },
        },
      );
    },
  },
  {
    id: '37',
    slug: 'browser-exploration-destructive-guard',
    description: 'ExplorationLedger tracks visited states and G5 blocks destructive controls',
    prompt: 'Explore page safely',
    run: async () => {
      const { ExplorationLedger, isDestructiveControl } = await import(
        '../packages/core/src/tools/exploration.js'
      );
      const ledger = new ExplorationLedger();
      ledger.add('http://localhost:8080/home', 'btn_1', 'Home');
      return [
        { kind: 'exploration', visited: ledger.visited(), report: ledger.report() },
        { kind: 'g5_guard', label: 'Delete Account', blocked: isDestructiveControl('Delete Account') },
        { kind: 'g5_guard', label: 'Next Page', blocked: isDestructiveControl('Next Page') },
      ];
    },
  },
  {
    id: '38',
    slug: 'desktop-focus-guard',
    description: 'Desktop G4 focus guard blocks terminal/sudo/polkit windows',
    prompt: 'Check focus guard',
    run: async () => {
      const { isGuardedFocusWindow } = await import('../packages/core/src/tools/exploration.js');
      return [
        { kind: 'g4_guard', window: 'Alacritty - bash', blocked: isGuardedFocusWindow('Alacritty - bash') },
        { kind: 'g4_guard', window: 'polkit-gnome-authentication-agent', blocked: isGuardedFocusWindow('polkit-gnome-authentication-agent') },
        { kind: 'g4_guard', window: 'fx-calc', blocked: isGuardedFocusWindow('fx-calc') },
      ];
    },
  },
  {
    id: '39',
    slug: 'subagent-explore-readonly',
    description: 'Subagent explore runs with read-only tools and capped summary',
    prompt: 'Explore codebase',
    run: async () => {
      const { spawnSubagent } = await import('../packages/core/src/loop/subagent.js');
      const res = await spawnSubagent({
        type: 'explore',
        prompt: 'Find entrypoints',
        adapter: makeAdapter('mock:qwen3.5:4b', [() => ({ delta: 'Found packages/cli/src/bin/fam.ts.' })]),
        tools: [mkTool('fs.read_file', 'fs_read_file', 0, true), mkTool('fs.write_file', 'fs_write_file', 1, false)],
        depth: 0,
      });
      return [{ kind: 'subagent_result', result: res }];
    },
  },
  {
    id: '40',
    slug: 'coder-role-fix-loop',
    description: 'FixLoopController failure digest and protected test guard',
    prompt: 'Diagnose failing test',
    run: async () => {
      const { buildFailureDigest, isProtectedTestPath } = await import(
        '../packages/core/src/loop/fix-loop.js'
      );
      const digest = buildFailureDigest('FAIL src/math.test.ts:14\nError: expected 2 to be 3');
      return [
        { kind: 'failure_digest', digest },
        { kind: 'test_integrity', path: 'tests/oracle/golden.jsonl', protected: isProtectedTestPath('tests/oracle/golden.jsonl', ['tests/**']) },
        { kind: 'test_integrity', path: 'src/math.ts', protected: isProtectedTestPath('src/math.ts', ['tests/**']) },
      ];
    },
  },
  {
    id: '41',
    slug: 'router-role-classification',
    description: 'Router role returns structured JSON classification',
    prompt: 'Classify: fix failing unit test in auth.ts',
    role: 'router',
    tier: 'min',
    run: () =>
      runLoopScenario(
        makeAdapter('mock:qwen2.5:1.5b', [
          () => ({
            delta: '{"intent":"coding","complexity":2,"tools":["fs_read_file","fs_apply_edit"]}',
            usage: { promptTokens: 35, completionTokens: 18 },
          }),
        ]),
        'Classify: fix failing unit test in auth.ts',
        { role: 'router', tier: 'min' },
      ),
  },
  {
    id: '42',
    slug: 'stream-abort-handling',
    description: 'Pre-aborted AbortSignal stops loop cleanly',
    prompt: 'Abort test',
    run: async () => {
      const controller = new AbortController();
      controller.abort();
      const adapter: ModelAdapter = {
        id: 'mock:qwen3.5:4b',
        caps: { tools: true, parallelTools: false, vision: false, jsonSchemaFormat: true, maxCtx: 8192 },
        async *chat() {
          yield { delta: 'partial' };
        },
        countTokens: () => 10,
      };
      const loop = new AgentLoop({ adapter });
      const events: Record<string, unknown>[] = [];
      try {
        for await (const ev of loop.run([{ role: 'user', content: 'Abort test' }], controller.signal)) {
          events.push({ kind: 'event', ...ev });
        }
      } catch (err) {
        events.push({
          kind: 'thrown_error',
          name: err instanceof Error ? err.name : 'Error',
          message: err instanceof Error ? err.message : String(err),
        });
      }
      return events;
    },
  },
];

async function main() {
  fs.mkdirSync(OUT_DIR, { recursive: true });
  for (const s of scenarios) {
    const file = path.join(OUT_DIR, `${s.id}-${s.slug}.jsonl`);
    const meta = {
      kind: 'meta',
      id: s.id,
      slug: s.slug,
      description: s.description,
      prompt: s.prompt,
      role: s.role ?? 'assistant',
      tier: s.tier ?? 'medium',
    };
    const rows = await s.run();
    const lines = [meta, ...rows].map((r) => JSON.stringify(r));
    fs.writeFileSync(file, lines.join('\n') + '\n', 'utf-8');
  }
  console.log(`Generated ${scenarios.length} golden oracle transcripts in ${OUT_DIR}`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
