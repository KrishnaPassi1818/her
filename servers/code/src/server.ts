import { Server } from '@modelcontextprotocol/sdk/server/index.js';
import { CallToolRequestSchema, ListToolsRequestSchema } from '@modelcontextprotocol/sdk/types.js';
import fs from 'node:fs';
import path from 'node:path';
import { capOutput, detectProjectRunner, parseDiagnostics, parseTestOutput, runExec } from './runners.js';

const TOOLS = [
  {
    name: 'diagnostics',
    description: 'Run compiler/linter diagnostics and return structured file:line:message items. Example: {"path":"src/index.ts"}',
    inputSchema: {
      type: 'object',
      properties: {
        path: { type: 'string' },
        cwd: { type: 'string' },
      },
    },
    annotations: { readOnlyHint: true },
  },
  {
    name: 'definition',
    description: 'Find symbol definitions across TS, Python, Rust, or Go files. Example: {"symbol":"AgentLoop"}',
    inputSchema: {
      type: 'object',
      properties: {
        symbol: { type: 'string' },
        path: { type: 'string' },
        cwd: { type: 'string' },
      },
      required: ['symbol'],
    },
    annotations: { readOnlyHint: true },
  },
  {
    name: 'references',
    description: 'Find all references to a symbol across the workspace. Example: {"symbol":"ModelScheduler"}',
    inputSchema: {
      type: 'object',
      properties: {
        symbol: { type: 'string' },
        path: { type: 'string' },
        cwd: { type: 'string' },
      },
      required: ['symbol'],
    },
    annotations: { readOnlyHint: true },
  },
  {
    name: 'symbols',
    description: 'List exported functions, classes, and types in a file. Example: {"path":"src/index.ts"}',
    inputSchema: {
      type: 'object',
      properties: {
        path: { type: 'string' },
        cwd: { type: 'string' },
      },
      required: ['path'],
    },
    annotations: { readOnlyHint: true },
  },
  {
    name: 'format',
    description: 'Format source files using project formatter (prettier/rustfmt/ruff). Example: {"path":"src/app.ts"}',
    inputSchema: {
      type: 'object',
      properties: {
        path: { type: 'string' },
        cwd: { type: 'string' },
      },
    },
    annotations: { readOnlyHint: false },
  },
  {
    name: 'lint',
    description: 'Run project linter (eslint/clippy/ruff) with optional autofix. Example: {"fix":false}',
    inputSchema: {
      type: 'object',
      properties: {
        path: { type: 'string' },
        fix: { type: 'boolean' },
        cwd: { type: 'string' },
      },
    },
    annotations: { readOnlyHint: false },
  },
  {
    name: 'typecheck',
    description: 'Run project typechecker (tsc --noEmit / pyright / cargo check). Example: {}',
    inputSchema: {
      type: 'object',
      properties: { cwd: { type: 'string' } },
    },
    annotations: { readOnlyHint: true },
  },
  {
    name: 'build',
    description: 'Run project build and return structured error digest. Example: {}',
    inputSchema: {
      type: 'object',
      properties: { cwd: { type: 'string' } },
    },
    annotations: { readOnlyHint: false },
  },
  {
    name: 'test_run',
    description: 'Auto-detect test runner (vitest/pytest/cargo/go) and return structured pass/fail digest. Example: {"selector":"auth"}',
    inputSchema: {
      type: 'object',
      properties: {
        selector: { type: 'string' },
        changed_only: { type: 'boolean' },
        coverage: { type: 'boolean' },
        cwd: { type: 'string' },
      },
    },
    annotations: { readOnlyHint: false },
  },
  {
    name: 'test_coverage_report',
    description: 'Run tests with coverage and return summary table. Example: {}',
    inputSchema: {
      type: 'object',
      properties: { cwd: { type: 'string' } },
    },
    annotations: { readOnlyHint: true },
  },
];

export function createCodeServer(): Server {
  const server = new Server(
    { name: 'fam-code', version: '0.1.0' },
    { capabilities: { tools: { listChanged: true } } },
  );

  server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: TOOLS }));

  server.setRequestHandler(CallToolRequestSchema, async (req) => {
    const { name, arguments: args = {} } = req.params;
    const cwd = typeof args['cwd'] === 'string' ? path.resolve(args['cwd']) : process.cwd();

    try {
      if (name === 'diagnostics' || name === 'typecheck') {
        const runner = detectProjectRunner(cwd);
        const res =
          runner === 'cargo'
            ? await runExec('cargo', ['check', '--message-format=short'], cwd)
            : runner === 'pytest'
              ? await runExec('python3', ['-m', 'py_compile', ...(typeof args['path'] === 'string' ? [args['path']] : [])], cwd)
              : await runExec('npx', ['tsc', '--noEmit'], cwd);
        const diags = parseDiagnostics(`${res.stdout}\n${res.stderr}`);
        return { content: [{ type: 'text', text: capOutput(JSON.stringify({ exitCode: res.exitCode, diagnostics: diags }, null, 2)) }] };
      }

      if (name === 'definition' || name === 'references') {
        const symbol = String(args['symbol'] || '');
        const target = typeof args['path'] === 'string' ? args['path'] : '.';
        const pattern =
          name === 'definition'
            ? `(function|class|const|interface|type|def|fn|struct|enum)\\s+${symbol}\\b`
            : `\\b${symbol}\\b`;
        const res = await runExec('rg', ['-n', '--max-count', '50', pattern, target], cwd);
        return { content: [{ type: 'text', text: capOutput(res.stdout || 'No matches found.') }] };
      }

      if (name === 'symbols') {
        const filePath = path.resolve(cwd, String(args['path'] || ''));
        const content = fs.readFileSync(filePath, 'utf8');
        const matches = content
          .split('\n')
          .map((l, i) => ({ line: i + 1, text: l.trim() }))
          .filter((item) => /^(export\s+)?(async\s+)?(function|class|interface|type|const|def|fn|pub\s+fn|struct|enum)\s+/.test(item.text));
        return { content: [{ type: 'text', text: capOutput(JSON.stringify(matches, null, 2)) }] };
      }

      if (name === 'format') {
        const runner = detectProjectRunner(cwd);
        const target = typeof args['path'] === 'string' ? [args['path']] : ['.'];
        const res =
          runner === 'cargo'
            ? await runExec('cargo', ['fmt'], cwd)
            : await runExec('npx', ['prettier', '--write', ...target], cwd);
        return { content: [{ type: 'text', text: capOutput(res.stdout || res.stderr || 'Formatted.') }], isError: res.exitCode !== 0 };
      }

      if (name === 'lint') {
        const runner = detectProjectRunner(cwd);
        const fix = Boolean(args['fix']);
        const res =
          runner === 'cargo'
            ? await runExec('cargo', ['clippy', '--', '-D', 'warnings'], cwd)
            : await runExec('npx', ['eslint', ...(fix ? ['--fix'] : []), typeof args['path'] === 'string' ? args['path'] : '.'], cwd);
        return { content: [{ type: 'text', text: capOutput(`${res.stdout}\n${res.stderr}`.trim() || 'Lint clean.') }], isError: res.exitCode !== 0 };
      }

      if (name === 'build') {
        const runner = detectProjectRunner(cwd);
        const res =
          runner === 'cargo'
            ? await runExec('cargo', ['build'], cwd)
            : await runExec('pnpm', ['build'], cwd);
        return { content: [{ type: 'text', text: capOutput(`${res.stdout}\n${res.stderr}`.trim() || 'Build succeeded.') }], isError: res.exitCode !== 0 };
      }

      if (name === 'test_run' || name === 'test_coverage_report') {
        const runner = detectProjectRunner(cwd);
        const selector = typeof args['selector'] === 'string' ? args['selector'] : undefined;
        const cov = name === 'test_coverage_report' || Boolean(args['coverage']);
        let res: { stdout: string; stderr: string; exitCode: number };
        if (runner === 'pytest') {
          res = await runExec('pytest', ['-q', ...(selector ? ['-k', selector] : [])], cwd);
        } else if (runner === 'cargo') {
          res = await runExec('cargo', ['test', ...(selector ? [selector] : [])], cwd);
        } else if (runner === 'go') {
          res = await runExec('go', ['test', ...(selector ? ['-run', selector] : []), './...'], cwd);
        } else {
          res = await runExec('npx', ['vitest', 'run', ...(cov ? ['--coverage'] : []), ...(selector ? [selector] : [])], cwd);
        }
        const structured = parseTestOutput(runner, res.stdout, res.stderr, res.exitCode);
        return { content: [{ type: 'text', text: JSON.stringify(structured, null, 2) }], isError: res.exitCode !== 0 };
      }

      return { content: [{ type: 'text', text: `Unknown code tool: ${name}` }], isError: true };
    } catch (err) {
      return { content: [{ type: 'text', text: `code.${name} error: ${err instanceof Error ? err.message : String(err)}` }], isError: true };
    }
  });

  return server;
}
