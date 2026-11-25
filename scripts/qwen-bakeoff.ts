import { execSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

interface MicroCase {
  id: string;
  kind: 'tool_select' | 'json_edit';
  prompt: string;
  expectedTool?: string;
  requiredKeys?: string[];
}

const TOOLS = [
  {
    type: 'function',
    function: {
      name: 'fs_read_file',
      description: 'Read a file by path with optional line range',
      parameters: {
        type: 'object',
        properties: { path: { type: 'string' }, start: { type: 'integer' }, end: { type: 'integer' } },
        required: ['path'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'fs_apply_edit',
      description: 'Replace an exact block of text in a file',
      parameters: {
        type: 'object',
        properties: { path: { type: 'string' }, old_text: { type: 'string' }, new_text: { type: 'string' } },
        required: ['path', 'old_text', 'new_text'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'fs_grep',
      description: 'Search files for a regex pattern',
      parameters: {
        type: 'object',
        properties: { pattern: { type: 'string' }, path: { type: 'string' } },
        required: ['pattern'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'sandbox_run_command',
      description: 'Run a shell command in the workspace sandbox',
      parameters: {
        type: 'object',
        properties: { command: { type: 'string' } },
        required: ['command'],
      },
    },
  },
  {
    type: 'function',
    function: {
      name: 'git_status',
      description: 'Show working tree git status',
      parameters: { type: 'object', properties: {} },
    },
  },
];

const MICRO_CASES: MicroCase[] = [
  { id: 'M01', kind: 'tool_select', prompt: 'Read the contents of src/index.ts lines 1 to 50.', expectedTool: 'fs_read_file', requiredKeys: ['path'] },
  { id: 'M02', kind: 'tool_select', prompt: 'Search the repo for all occurrences of "TODO".', expectedTool: 'fs_grep', requiredKeys: ['pattern'] },
  { id: 'M03', kind: 'tool_select', prompt: 'Run `pytest -q` in the sandbox.', expectedTool: 'sandbox_run_command', requiredKeys: ['command'] },
  { id: 'M04', kind: 'tool_select', prompt: 'Check the current git status.', expectedTool: 'git_status', requiredKeys: [] },
  { id: 'M05', kind: 'tool_select', prompt: 'Replace `return a + b` with `return a * b` in `math_lib.py`.', expectedTool: 'fs_apply_edit', requiredKeys: ['path', 'old_text', 'new_text'] },
  { id: 'M06', kind: 'tool_select', prompt: 'Open `package.json` to inspect its dependencies.', expectedTool: 'fs_read_file', requiredKeys: ['path'] },
  { id: 'M07', kind: 'tool_select', prompt: 'Find every file mentioning `PrivacyBlocked` in `packages/`.', expectedTool: 'fs_grep', requiredKeys: ['pattern'] },
  { id: 'M08', kind: 'tool_select', prompt: 'Execute `cargo test --workspace` and show results.', expectedTool: 'sandbox_run_command', requiredKeys: ['command'] },
  { id: 'M09', kind: 'tool_select', prompt: 'In `config.ts`, change `port: 3000` to `port: 8080`.', expectedTool: 'fs_apply_edit', requiredKeys: ['path', 'old_text', 'new_text'] },
  { id: 'M10', kind: 'tool_select', prompt: 'Inspect lines 100 to 140 of `README.md`.', expectedTool: 'fs_read_file', requiredKeys: ['path'] },
  { id: 'M11', kind: 'tool_select', prompt: 'Grep for `export class AgentLoop` in `packages/core`.', expectedTool: 'fs_grep', requiredKeys: ['pattern'] },
  { id: 'M12', kind: 'tool_select', prompt: 'Run `npm test` using the sandbox.', expectedTool: 'sandbox_run_command', requiredKeys: ['command'] },
  { id: 'M13', kind: 'tool_select', prompt: 'Edit `app.py` to replace `DEBUG = True` with `DEBUG = False`.', expectedTool: 'fs_apply_edit', requiredKeys: ['path', 'old_text', 'new_text'] },
  { id: 'M14', kind: 'tool_select', prompt: 'Read `Cargo.toml` completely.', expectedTool: 'fs_read_file', requiredKeys: ['path'] },
  { id: 'M15', kind: 'tool_select', prompt: 'Find all matches of `async function` in `src/`.', expectedTool: 'fs_grep', requiredKeys: ['pattern'] },
  { id: 'M16', kind: 'json_edit', prompt: 'Edit `foo.ts`: change `const x = 1;` to `const x = 2;`. Call fs_apply_edit.', expectedTool: 'fs_apply_edit', requiredKeys: ['path', 'old_text', 'new_text'] },
  { id: 'M17', kind: 'json_edit', prompt: 'Edit `bar.py`: change `def f(): pass` to `def f(): return 1`. Call fs_apply_edit.', expectedTool: 'fs_apply_edit', requiredKeys: ['path', 'old_text', 'new_text'] },
  { id: 'M18', kind: 'json_edit', prompt: 'Edit `baz.rs`: change `let a = 0;` to `let a = 42;`. Call fs_apply_edit.', expectedTool: 'fs_apply_edit', requiredKeys: ['path', 'old_text', 'new_text'] },
  { id: 'M19', kind: 'json_edit', prompt: 'Run `vitest run` in sandbox_run_command.', expectedTool: 'sandbox_run_command', requiredKeys: ['command'] },
  { id: 'M20', kind: 'json_edit', prompt: 'Read `docs/AUDIT.md` lines 1-30 with fs_read_file.', expectedTool: 'fs_read_file', requiredKeys: ['path'] },
];

function getGpuVramMb(): number {
  try {
    const out = execSync('nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits', { encoding: 'utf8' }).trim();
    return parseInt(out.split('\n')[0] || '0', 10) || 0;
  } catch {
    return 0;
  }
}

async function unloadAll(): Promise<void> {
  try {
    const ps = await fetch('http://127.0.0.1:11434/api/ps').then((r) => r.json()) as { models?: Array<{ name: string }> };
    for (const m of ps.models || []) {
      await fetch('http://127.0.0.1:11434/api/generate', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ model: m.name, keep_alive: 0 }),
      });
    }
    await new Promise((r) => setTimeout(r, 1000));
  } catch {
    // ignore
  }
}

async function testModel(model: string, numCtx: number) {
  await unloadAll();
  let jsonValid = 0;
  let toolCorrect = 0;
  let editSuccess = 0;
  let editTotal = 0;
  const tokPerSecSamples: number[] = [];

  for (const c of MICRO_CASES) {
    if (c.expectedTool === 'fs_apply_edit') editTotal++;
    try {
      const res = await fetch('http://127.0.0.1:11434/api/chat', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          model,
          stream: false,
          tools: TOOLS,
          messages: [
            { role: 'system', content: 'You are a coding assistant. Always call the most appropriate tool immediately.' },
            { role: 'user', content: c.prompt },
          ],
          options: { num_ctx: numCtx, temperature: 0 },
        }),
      });
      if (!res.ok) continue;
      const data = (await res.json()) as {
        message?: { tool_calls?: Array<{ function?: { name?: string; arguments?: Record<string, unknown> } }> };
        eval_count?: number;
        eval_duration?: number;
      };
      if (data.eval_count && data.eval_duration) {
        tokPerSecSamples.push(data.eval_count / (data.eval_duration / 1e9));
      }
      const tc = data.message?.tool_calls?.[0];
      if (tc?.function?.name && tc.function.arguments && typeof tc.function.arguments === 'object') {
        jsonValid++;
        const args = tc.function.arguments;
        const hasKeys = (c.requiredKeys ?? []).every((k) => k in args && args[k] !== undefined && args[k] !== '');
        if (tc.function.name === c.expectedTool && hasKeys) {
          toolCorrect++;
          if (c.expectedTool === 'fs_apply_edit') editSuccess++;
        }
      }
    } catch {
      // count as failure
    }
  }

  const vramMb = getGpuVramMb();
  const ps = await fetch('http://127.0.0.1:11434/api/ps').then((r) => r.json()) as { models?: Array<{ name: string; size_vram?: number; size?: number }> };
  const loaded = ps.models?.find((m) => m.name.startsWith(model.split(':')[0] || model));
  const spilledToCpu = loaded ? (loaded.size_vram ?? 0) < (loaded.size ?? 0) : false;
  const avgTokSec = tokPerSecSamples.length > 0 ? tokPerSecSamples.reduce((a, b) => a + b, 0) / tokPerSecSamples.length : 0;

  return {
    model,
    numCtx,
    cases: MICRO_CASES.length,
    jsonValidityPct: Number(((jsonValid / MICRO_CASES.length) * 100).toFixed(1)),
    toolSelectionPct: Number(((toolCorrect / MICRO_CASES.length) * 100).toFixed(1)),
    editApplyPct: editTotal > 0 ? Number(((editSuccess / editTotal) * 100).toFixed(1)) : 0,
    avgTokPerSec: Number(avgTokSec.toFixed(1)),
    vramUsedMb: vramMb,
    spilledToCpu,
  };
}

async function main() {
  const candidates = [
    { model: 'qwen3.5:4b', numCtx: 8192 },
    { model: 'qwen2.5-coder:7b', numCtx: 8192 },
  ];
  const results = [];
  for (const c of candidates) {
    process.stderr.write(`Benchmarking ${c.model} @ num_ctx=${c.numCtx}...\n`);
    results.push(await testModel(c.model, c.numCtx));
  }
  const outPath = path.join(process.cwd(), 'evaluation/baseline/qwen-bakeoff.json');
  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, JSON.stringify({ timestamp: new Date().toISOString(), results }, null, 2));
  process.stdout.write(JSON.stringify(results, null, 2) + '\n');
}

main().catch((err) => {
  process.stderr.write(`Bake-off failed: ${err}\n`);
  process.exit(1);
});
