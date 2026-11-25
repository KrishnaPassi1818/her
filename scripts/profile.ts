import { performance } from 'node:perf_hooks';
import { execFileSync, spawn } from 'node:child_process';
import path from 'node:path';
import { AgentLoop, ContextManager, PromptBuilder, loadConfig } from '../packages/core/src/index.js';
import type { ModelAdapter, ChatChunk } from '../packages/shared/src/index.js';

async function measureColdStart(): Promise<number> {
  const cliPath = path.join(process.cwd(), 'packages/cli/dist/bin/fam.js');
  const t0 = performance.now();
  execFileSync('node', [cliPath, '--version'], { stdio: 'ignore' });
  return performance.now() - t0;
}

async function measurePerTurnOverhead(): Promise<{ p50Ms: number; p95Ms: number; samples: number[] }> {
  const zeroLatencyAdapter: ModelAdapter = {
    id: 'mock:zero-latency',
    caps: { tools: true, parallelTools: false, vision: false, jsonSchemaFormat: true, maxCtx: 8192 },
    async *chat(): AsyncIterable<ChatChunk> {
      yield { delta: 'ok', usage: { promptTokens: 50, completionTokens: 2 } };
    },
    countTokens: (s: string) => Math.ceil(s.length / 4),
  };

  const loop = new AgentLoop({
    adapter: zeroLatencyAdapter,
    promptBuilder: new PromptBuilder(),
    contextManager: new ContextManager({ modelId: 'ollama:qwen3.5:4b' }),
  });

  const samples: number[] = [];
  for (let i = 0; i < 20; i++) {
    const t0 = performance.now();
    for await (const _ev of loop.run([{ role: 'user', content: `Turn ${i}` }])) {
      // drain
    }
    samples.push(performance.now() - t0);
  }
  const sorted = [...samples].sort((a, b) => a - b);
  return {
    p50Ms: sorted[Math.floor(sorted.length * 0.5)] ?? 0,
    p95Ms: sorted[Math.floor(sorted.length * 0.95)] ?? 0,
    samples,
  };
}

async function measureIpcLatency(): Promise<number> {
  const binPath = path.join(process.cwd(), 'target/debug/fam-fs');
  const t0 = performance.now();
  return new Promise((resolve) => {
    const child = spawn(binPath, ['--root', process.cwd()], { stdio: ['pipe', 'pipe', 'pipe'] });
    const req = JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2024-11-05', capabilities: {}, clientInfo: { name: 'profile', version: '0.1.0' } } }) + '\n';
    let buf = '';
    child.stdout.on('data', (chunk: Buffer) => {
      buf += chunk.toString('utf8');
      if (buf.includes('\n')) {
        const elapsed = performance.now() - t0;
        child.kill();
        resolve(elapsed);
      }
    });
    child.on('error', () => resolve(-1));
    child.stdin.write(req);
    setTimeout(() => {
      child.kill();
      resolve(-1);
    }, 3000);
  });
}

async function measureOllamaTtft(model = 'qwen3.5:4b'): Promise<{ ttftMs: number; ok: boolean }> {
  const t0 = performance.now();
  try {
    const res = await fetch('http://127.0.0.1:11434/api/chat', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        model,
        messages: [{ role: 'user', content: 'Say hi in one word.' }],
        stream: true,
        options: { num_ctx: 4096, num_predict: 8 },
      }),
    });
    if (!res.ok || !res.body) return { ttftMs: -1, ok: false };
    const reader = res.body.getReader();
    await reader.read();
    const ttftMs = performance.now() - t0;
    await reader.cancel();
    return { ttftMs, ok: true };
  } catch {
    return { ttftMs: -1, ok: false };
  }
}

async function main() {
  const tCfg0 = performance.now();
  loadConfig();
  const configLoadMs = performance.now() - tCfg0;

  const coldStartMs = await measureColdStart();
  const turnOverhead = await measurePerTurnOverhead();
  const ipcInitMs = await measureIpcLatency();
  const ttft = await measureOllamaTtft('qwen3.5:4b');
  const rssMb = Math.round((process.memoryUsage().rss / (1024 * 1024)) * 10) / 10;

  const report = {
    timestamp: new Date().toISOString(),
    coldStartMs: Number(coldStartMs.toFixed(2)),
    configLoadMs: Number(configLoadMs.toFixed(2)),
    perTurnOverheadMs: {
      p50: Number(turnOverhead.p50Ms.toFixed(2)),
      p95: Number(turnOverhead.p95Ms.toFixed(2)),
    },
    famFsIpcInitMs: Number(ipcInitMs.toFixed(2)),
    ollamaTtftMs: ttft.ok ? Number(ttft.ttftMs.toFixed(2)) : null,
    rssMb,
  };

  process.stdout.write(JSON.stringify(report, null, 2) + '\n');
}

main().catch((err) => {
  process.stderr.write(`Profile failed: ${err}\n`);
  process.exit(1);
});
