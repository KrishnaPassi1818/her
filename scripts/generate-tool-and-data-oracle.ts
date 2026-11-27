import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import {
  BUILTIN_TOOL_HANDLERS,
  BlobStore,
  MemoryDatabase,
  MemoryService,
  TodoManager,
  Scratchpad,
  handleRemember,
  handleTodo,
  handleScratch,
  ToolValidator,
  repairToolName,
  PermissionGate,
  PrivacyGate,
  loadConfig,
  Tracer,
} from '../packages/core/src/index.js';
import type { ToolDescriptor } from '../packages/shared/src/types/index.js';

const TOOLS_DIR = path.resolve('tests/oracle/tools');
const DATA_DIR = path.resolve('tests/oracle/data');
const FIXTURES_DIR = path.resolve('tests/oracle/fixtures');

interface ToolOracleCase {
  name: string;
  input: Record<string, unknown>;
  output: unknown;
  isError?: boolean;
}

function writeToolOracle(filename: string, tool: string, cases: ToolOracleCase[]) {
  fs.writeFileSync(
    path.join(TOOLS_DIR, filename),
    JSON.stringify({ tool, cases }, null, 2) + '\n',
    'utf-8',
  );
}

async function generateToolOracles() {
  fs.mkdirSync(TOOLS_DIR, { recursive: true });
  fs.mkdirSync(FIXTURES_DIR, { recursive: true });

  // Shared fixtures: unicode, large file, CSV
  const unicodeText = 'Hello 世界 🚀 café naïve résumé — line 1\nLine 2: αβγδ\n';
  fs.writeFileSync(path.join(FIXTURES_DIR, 'unicode.txt'), unicodeText, 'utf-8');
  const largeLines = Array.from({ length: 400 }, (_, i) => `row_${String(i).padStart(4, '0')}: payload_${'x'.repeat(30)}`);
  fs.writeFileSync(path.join(FIXTURES_DIR, 'large.txt'), largeLines.join('\n') + '\n', 'utf-8');
  fs.writeFileSync(path.join(FIXTURES_DIR, 'sample.csv'), 'id,name,score\n1,Alice,95\n2,Bob,88\n', 'utf-8');

  // 1. Built-in echo
  const echoCases: ToolOracleCase[] = [];
  for (const [name, input] of [
    ['ascii', { text: 'hello world' }],
    ['unicode', { text: unicodeText.trim() }],
    ['empty', { text: '' }],
  ] as const) {
    const res = await BUILTIN_TOOL_HANDLERS.echo({ ...input });
    echoCases.push({ name, input: { ...input }, output: res.content, isError: !!res.isError });
  }
  writeToolOracle('builtin-echo.json', 'echo', echoCases);

  // 2. BlobStore offload + read/grep
  const blobDir = path.join(FIXTURES_DIR, 'blobs');
  fs.rmSync(blobDir, { recursive: true, force: true });
  const blobStore = new BlobStore(blobDir);
  const largeContent = fs.readFileSync(path.join(FIXTURES_DIR, 'large.txt'), 'utf-8');
  const shouldOffload = blobStore.shouldOffload(largeContent);
  const stored = blobStore.store(largeContent);
  const handle = stored.handle;
  const readSlice = blobStore.read(handle, 1, 5);
  const grepSlice = blobStore.grep(handle, 'row_0100');
  writeToolOracle('blob-store.json', 'blob_store', [
    { name: 'offload_large', input: { bytes: largeContent.length }, output: { shouldOffload, handle, lines: stored.lines, bytes: stored.bytes } },
    { name: 'blob_read_range', input: { handle, startLine: 1, endLine: 5 }, output: readSlice },
    { name: 'blob_grep_match', input: { handle, pattern: 'row_0100' }, output: grepSlice },
    { name: 'blob_read_missing', input: { handle: 'blob_nonexistent', startLine: 1, endLine: 5 }, output: (() => { try { return blobStore.read('blob_nonexistent', 1, 5); } catch (e) { return String(e); } })(), isError: true },
  ]);

  // 3. Memory tools (remember, todo, scratch)
  const memDb = new MemoryDatabase({ inMemory: true });
  const memSvc = new MemoryService({ db: memDb });
  const todoMgr = new TodoManager();
  const scratch = new Scratchpad();
  const remRes = await handleRemember(memSvc, { kind: 'semantic', text: 'Rust workspace uses edition 2024', scope: 'project', tags: ['rust'] });
  const todoAdd = await handleTodo(todoMgr, { action: 'add', text: 'Verify oracle' });
  const todoList = await handleTodo(todoMgr, { action: 'list' });
  const scratchSet = await handleScratch(scratch, { action: 'set', key: 'target', value: 'fam-cli' });
  const scratchGet = await handleScratch(scratch, { action: 'get', key: 'target' });
  writeToolOracle('memory-tools.json', 'memory', [
    { name: 'remember_semantic', input: { kind: 'semantic', text: 'Rust workspace uses edition 2024', scope: 'project' }, output: remRes },
    { name: 'todo_add', input: { action: 'add', text: 'Verify oracle' }, output: todoAdd },
    { name: 'todo_list', input: { action: 'list' }, output: todoList },
    { name: 'scratch_set', input: { action: 'set', key: 'target', value: 'fam-cli' }, output: scratchSet },
    { name: 'scratch_get', input: { action: 'get', key: 'target' }, output: scratchGet },
  ]);

  // 4. Validator & Repair oracle
  const validator = new ToolValidator();
  const sampleDesc: ToolDescriptor = {
    name: 'fs.read_file',
    alias: 'fs_read_file',
    description: 'Read file',
    tier: 0,
    category: 'fs',
    timeoutMs: 5000,
    annotations: { readOnlyHint: true },
    inputSchema: {
      type: 'object',
      properties: {
        path: { type: 'string' },
        start: { type: 'number' },
        end: { type: 'number' },
        options: { type: 'object' },
      },
      required: ['path'],
    },
  };
  const repairedOk = validator.repairArguments({ path: 'a.ts', start: '1', end: '20', options: '{"encoding":"utf8"}' }, sampleDesc);
  const valOk = validator.validateAndCoerce(sampleDesc, repairedOk);
  const valMissing = validator.validateAndCoerce(sampleDesc, {});
  writeToolOracle('validator-repair.json', 'tool_validator', [
    { name: 'coerce_and_repair_valid', input: { path: 'a.ts', start: '1', end: '20', options: '{"encoding":"utf8"}' }, output: valOk },
    { name: 'missing_required_field', input: {}, output: valMissing, isError: !valMissing.valid },
    { name: 'repair_name_dot', input: { name: 'fs.read_file' }, output: repairToolName('fs.read_file', ['fs_read_file']) },
    { name: 'repair_name_typo', input: { name: 'fs_read_fil' }, output: repairToolName('fs_read_fil', ['fs_read_file']) },
  ]);

  // 5. PermissionGate & PrivacyGate oracle
  const gate = new PermissionGate({ allow: ['fs_read_*'], deny: ['fs_trash'], commandPrefixAllowlist: ['git status'] });
  const pg = new PrivacyGate({
    localOnlyPaths: ['**/.env*', '**/secrets/**'],
    secretRegexes: ['(?:AIza[0-9A-Za-z\\-_]{35})', '(?:ghp_[0-9a-zA-Z]{36})'],
    failClosed: true,
  });
  writeToolOracle('policy-privacy.json', 'policy_and_privacy', [
    { name: 'tier0_allowed', input: { tool: 'fs_read_file', tier: 0 }, output: gate.check('fs_read_file', 0, { path: 'README.md' }) },
    { name: 'deny_overrides_allow', input: { tool: 'fs_trash', tier: 2 }, output: gate.check('fs_trash', 2, { path: 'a.txt' }) },
    { name: 'tier3_cmd_allowlist', input: { tool: 'sandbox_run_command', tier: 3, command: 'git status' }, output: gate.check('sandbox_run_command', 3, { command: 'git status' }) },
    { name: 'tier4_admin_never_auto', input: { tool: 'admin_exec', tier: 4 }, output: gate.check('admin_exec', 4, {}) },
    { name: 'privacy_env_path', input: { path: '.env.local' }, output: pg.isLocalOnlyPath('.env.local') },
    { name: 'privacy_secret_detect', input: { text: 'key=ghp_1234567890abcdef1234567890abcdef1234' }, output: pg.detectSecrets('key=ghp_1234567890abcdef1234567890abcdef1234') },
  ]);

  // 6. Rust fam-fs MCP stdio oracle (live handshake + list_dir + read_file unicode)
  if (fs.existsSync('target/debug/fam-fs')) {
    const reqs = [
      JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2024-11-05', capabilities: {}, clientInfo: { name: 'oracle', version: '1.0' } } }),
      JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
      JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'read_file', arguments: { path: 'tests/oracle/fixtures/unicode.txt', start: 1, end: 10 } } }),
      JSON.stringify({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'read_file', arguments: { path: '../../etc/passwd', start: 1, end: 5 } } }),
    ].join('\n') + '\n';
    const raw = execFileSync('target/debug/fam-fs', ['--root', '.'], { input: reqs, encoding: 'utf-8' });
    const responses = raw.trim().split('\n').map((l) => JSON.parse(l));
    writeToolOracle('fam-fs-mcp.json', 'fam-fs', [
      { name: 'unicode_read_file', input: { path: 'tests/oracle/fixtures/unicode.txt', start: 1, end: 10 }, output: responses[1] ?? null },
      { name: 'path_traversal_rejected', input: { path: '../../etc/passwd', start: 1, end: 5 }, output: responses[2] ?? null, isError: true },
    ]);
  }
}

async function generateDataOracles() {
  fs.mkdirSync(DATA_DIR, { recursive: true });
  fs.mkdirSync(path.join(DATA_DIR, 'config'), { recursive: true });

  // 1. Sample SQLite memory DB
  const dbPath = path.join(DATA_DIR, 'memory.sqlite');
  fs.rmSync(dbPath, { force: true });
  fs.rmSync(dbPath + '-wal', { force: true });
  fs.rmSync(dbPath + '-shm', { force: true });
  const db = new MemoryDatabase({ dbPath });
  const now = 1795800000000;
  db.insertMemory({
    id: 'mem_oracle_1',
    kind: 'semantic',
    text: 'User prefers concise responses and Rust edition 2024.',
    tags: ['preference', 'rust'],
    scope: 'global',
    importance: 0.9,
    privacy: 'normal',
    source: 'user',
    createdAt: now,
    lastUsedAt: now,
    useCount: 2,
  });
  db.insertMemory({
    id: 'mem_oracle_2',
    kind: 'episodic',
    text: 'Completed Phase 0 audit and froze contracts.',
    tags: ['phase0'],
    scope: 'project',
    importance: 0.7,
    privacy: 'normal',
    source: 'assistant',
    createdAt: now + 1000,
    lastUsedAt: now + 1000,
    useCount: 1,
  });

  // 2. Sample Trace JSONL
  const traceDir = path.join(DATA_DIR, 'traces');
  fs.rmSync(traceDir, { recursive: true, force: true });
  const tracer = new Tracer({ sessionId: 'sess_oracle_1', runId: 'run_oracle_1', traceDir });
  tracer.emit('session_start', { model: 'ollama:qwen3.5:4b', role: 'assistant' });
  tracer.emit('tool_call', { name: 'echo', args: { text: 'oracle' } });
  tracer.emit('tool_result', { name: 'echo', isError: false });
  tracer.emit('session_end', { totalTokens: 42 });

  // 3. Sample Configs + Effective Config
  for (const f of fs.readdirSync('config')) {
    if (f.endsWith('.toml')) {
      fs.copyFileSync(path.join('config', f), path.join(DATA_DIR, 'config', f));
    }
  }
  const effective = loadConfig({ configDir: 'config' });
  fs.writeFileSync(
    path.join(DATA_DIR, 'effective-config.json'),
    JSON.stringify(effective, null, 2) + '\n',
    'utf-8',
  );
}

async function main() {
  await generateToolOracles();
  await generateDataOracles();
  console.log('Generated tool and data oracles in tests/oracle/tools and tests/oracle/data');
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
