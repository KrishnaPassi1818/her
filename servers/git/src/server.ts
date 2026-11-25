import { Server } from '@modelcontextprotocol/sdk/server/index.js';
import { CallToolRequestSchema, ListToolsRequestSchema } from '@modelcontextprotocol/sdk/types.js';
import { execFile } from 'node:child_process';
import path from 'node:path';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const MAX_OUTPUT_BYTES = 8000;

const DISABLED_REMOTE_SUBCOMMANDS = new Set(['push', 'fetch', 'pull', 'remote', 'clone', 'ls-remote']);

export function assertLocalGitSafe(subcommand: string): void {
  if (DISABLED_REMOTE_SUBCOMMANDS.has(subcommand.toLowerCase())) {
    throw new Error(`[D5] Remote git operation '${subcommand}' is disabled by policy.`);
  }
}

async function runGit(args: string[], cwd: string): Promise<{ stdout: string; stderr: string; exitCode: number }> {
  const sub = args[0] ?? '';
  assertLocalGitSafe(sub);
  try {
    const res = await execFileAsync('git', args, { cwd, timeout: 30000, maxBuffer: 4 * 1024 * 1024 });
    return { stdout: res.stdout, stderr: res.stderr, exitCode: 0 };
  } catch (err: unknown) {
    const e = err as { stdout?: string; stderr?: string; code?: number; message?: string };
    return {
      stdout: e.stdout ?? '',
      stderr: e.stderr ?? e.message ?? '',
      exitCode: typeof e.code === 'number' ? e.code : 1,
    };
  }
}

function cap(text: string): string {
  if (Buffer.byteLength(text, 'utf8') <= MAX_OUTPUT_BYTES) return text;
  return `${text.slice(0, MAX_OUTPUT_BYTES)}\n[truncated — narrow path or -n limit]`;
}

const TOOLS = [
  { name: 'status', description: 'Show structured git working tree status. Example: {}', inputSchema: { type: 'object', properties: { cwd: { type: 'string' } } }, annotations: { readOnlyHint: true } },
  { name: 'diff', description: 'Show git diff (staged or working tree). Example: {"staged":false}', inputSchema: { type: 'object', properties: { staged: { type: 'boolean' }, path: { type: 'string' }, cwd: { type: 'string' } } }, annotations: { readOnlyHint: true } },
  { name: 'log', description: 'Show recent commit log. Example: {"limit":10}', inputSchema: { type: 'object', properties: { limit: { type: 'integer' }, cwd: { type: 'string' } } }, annotations: { readOnlyHint: true } },
  { name: 'show', description: 'Show a specific commit or ref. Example: {"ref":"HEAD"}', inputSchema: { type: 'object', properties: { ref: { type: 'string' }, cwd: { type: 'string' } }, required: ['ref'] }, annotations: { readOnlyHint: true } },
  { name: 'blame', description: 'Show line-by-line git blame for a file. Example: {"path":"src/index.ts"}', inputSchema: { type: 'object', properties: { path: { type: 'string' }, cwd: { type: 'string' } }, required: ['path'] }, annotations: { readOnlyHint: true } },
  { name: 'add', description: 'Stage file(s) for commit. Example: {"paths":["src/a.ts"]}', inputSchema: { type: 'object', properties: { paths: { type: 'array', items: { type: 'string' } }, cwd: { type: 'string' } }, required: ['paths'] }, annotations: { readOnlyHint: false } },
  { name: 'commit', description: 'Create a local commit with a message. Example: {"message":"fix: off-by-one"}', inputSchema: { type: 'object', properties: { message: { type: 'string' }, cwd: { type: 'string' } }, required: ['message'] }, annotations: { readOnlyHint: false } },
  { name: 'branch', description: 'List or create local branches. Example: {"name":"feat/x"}', inputSchema: { type: 'object', properties: { name: { type: 'string' }, cwd: { type: 'string' } } }, annotations: { readOnlyHint: false } },
  { name: 'switch', description: 'Switch to a local branch. Example: {"branch":"main"}', inputSchema: { type: 'object', properties: { branch: { type: 'string' }, create: { type: 'boolean' }, cwd: { type: 'string' } }, required: ['branch'] }, annotations: { readOnlyHint: false } },
  { name: 'stash', description: 'Stash or pop local changes. Example: {"action":"push"}', inputSchema: { type: 'object', properties: { action: { type: 'string', enum: ['push', 'pop', 'list'] }, cwd: { type: 'string' } } }, annotations: { readOnlyHint: false } },
  { name: 'restore', description: 'Restore working tree file(s). Example: {"paths":["src/a.ts"]}', inputSchema: { type: 'object', properties: { paths: { type: 'array', items: { type: 'string' } }, staged: { type: 'boolean' }, cwd: { type: 'string' } }, required: ['paths'] }, annotations: { readOnlyHint: false, destructiveHint: true } },
  { name: 'tag', description: 'List or create a local git tag. Example: {"name":"v0.1.0"}', inputSchema: { type: 'object', properties: { name: { type: 'string' }, cwd: { type: 'string' } } }, annotations: { readOnlyHint: false } },
  { name: 'merge', description: 'Merge a local branch into current HEAD. Example: {"branch":"feat/x"}', inputSchema: { type: 'object', properties: { branch: { type: 'string' }, cwd: { type: 'string' } }, required: ['branch'] }, annotations: { readOnlyHint: false } },
  { name: 'rebase', description: 'Rebase current branch onto a local target. Example: {"onto":"main"}', inputSchema: { type: 'object', properties: { onto: { type: 'string' }, cwd: { type: 'string' } }, required: ['onto'] }, annotations: { readOnlyHint: false, destructiveHint: true } },
  { name: 'worktree', description: 'List, add, or remove git worktrees. Example: {"action":"list"}', inputSchema: { type: 'object', properties: { action: { type: 'string', enum: ['list', 'add', 'remove'] }, path: { type: 'string' }, branch: { type: 'string' }, cwd: { type: 'string' } }, required: ['action'] }, annotations: { readOnlyHint: false } },
  { name: 'bisect', description: 'Run git bisect step (start, good, bad, reset). Example: {"action":"start"}', inputSchema: { type: 'object', properties: { action: { type: 'string', enum: ['start', 'good', 'bad', 'reset'] }, rev: { type: 'string' }, cwd: { type: 'string' } }, required: ['action'] }, annotations: { readOnlyHint: false } },
];

export function createGitServer(): Server {
  const server = new Server(
    { name: 'fam-git', version: '0.1.0' },
    { capabilities: { tools: { listChanged: true } } },
  );

  server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: TOOLS }));

  server.setRequestHandler(CallToolRequestSchema, async (req) => {
    const { name, arguments: args = {} } = req.params;
    const cwd = typeof args['cwd'] === 'string' ? path.resolve(args['cwd']) : process.cwd();

    try {
      let res: { stdout: string; stderr: string; exitCode: number };
      switch (name) {
        case 'status':
          res = await runGit(['status', '--porcelain=v1', '-b'], cwd);
          break;
        case 'diff':
          res = await runGit(['diff', ...(args['staged'] ? ['--cached'] : []), ...(typeof args['path'] === 'string' ? ['--', args['path']] : [])], cwd);
          break;
        case 'log':
          res = await runGit(['log', `-n${typeof args['limit'] === 'number' ? args['limit'] : 10}`, '--oneline'], cwd);
          break;
        case 'show':
          res = await runGit(['show', '--stat', String(args['ref'])], cwd);
          break;
        case 'blame':
          res = await runGit(['blame', '--line-porcelain', String(args['path'])], cwd);
          break;
        case 'add':
          res = await runGit(['add', ...((args['paths'] as string[]) || [])], cwd);
          break;
        case 'commit':
          res = await runGit(['commit', '-m', String(args['message'])], cwd);
          break;
        case 'branch':
          res = await runGit(typeof args['name'] === 'string' ? ['branch', args['name']] : ['branch', '--list'], cwd);
          break;
        case 'switch':
          res = await runGit(['switch', ...(args['create'] ? ['-c'] : []), String(args['branch'])], cwd);
          break;
        case 'stash':
          res = await runGit(['stash', String(args['action'] || 'list')], cwd);
          break;
        case 'restore':
          res = await runGit(['restore', ...(args['staged'] ? ['--staged'] : []), ...((args['paths'] as string[]) || [])], cwd);
          break;
        case 'tag':
          res = await runGit(typeof args['name'] === 'string' ? ['tag', args['name']] : ['tag', '--list'], cwd);
          break;
        case 'merge':
          res = await runGit(['merge', String(args['branch'])], cwd);
          break;
        case 'rebase':
          res = await runGit(['rebase', String(args['onto'])], cwd);
          break;
        case 'worktree': {
          const act = String(args['action']);
          if (act === 'list') res = await runGit(['worktree', 'list'], cwd);
          else if (act === 'add') res = await runGit(['worktree', 'add', String(args['path']), ...(typeof args['branch'] === 'string' ? [args['branch']] : [])], cwd);
          else res = await runGit(['worktree', 'remove', String(args['path'])], cwd);
          break;
        }
        case 'bisect':
          res = await runGit(['bisect', String(args['action']), ...(typeof args['rev'] === 'string' ? [args['rev']] : [])], cwd);
          break;
        default:
          return { content: [{ type: 'text', text: `Unknown git tool: ${name}` }], isError: true };
      }

      const out = cap(`${res.stdout}${res.stderr ? `\n${res.stderr}` : ''}`.trim() || 'ok');
      return { content: [{ type: 'text', text: out }], isError: res.exitCode !== 0 };
    } catch (err) {
      return { content: [{ type: 'text', text: `git.${name} error: ${err instanceof Error ? err.message : String(err)}` }], isError: true };
    }
  });

  return server;
}
