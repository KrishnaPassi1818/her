import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);

export type HookEvent =
  | 'PreToolUse'
  | 'PostToolUse'
  | 'UserPromptSubmit'
  | 'Stop'
  | 'SessionStart';

export interface HookPayload {
  event: HookEvent;
  toolName?: string;
  args?: Record<string, unknown>;
  result?: string;
  isError?: boolean;
  prompt?: string;
  cwd?: string;
}

export interface HookOutcome {
  blocked?: boolean;
  reason?: string;
  modifiedArgs?: Record<string, unknown>;
  output?: string;
}

export type HookHandler = (payload: HookPayload) => Promise<HookOutcome | void> | HookOutcome | void;

export class HookManager {
  private readonly handlers = new Map<HookEvent, HookHandler[]>();
  private readonly shellHooks = new Map<HookEvent, string[]>();

  public register(event: HookEvent, handler: HookHandler): void {
    const list = this.handlers.get(event) ?? [];
    list.push(handler);
    this.handlers.set(event, list);
  }

  public registerShellHook(event: HookEvent, command: string): void {
    const list = this.shellHooks.get(event) ?? [];
    list.push(command);
    this.shellHooks.set(event, list);
  }

  public async run(payload: HookPayload): Promise<HookOutcome> {
    let currentArgs = payload.args;
    const outputs: string[] = [];

    for (const h of this.handlers.get(payload.event) ?? []) {
      const res = await h({ ...payload, args: currentArgs });
      if (res) {
        if (res.output) outputs.push(res.output);
        if (res.modifiedArgs) currentArgs = res.modifiedArgs;
        if (res.blocked) {
          return { blocked: true, reason: res.reason, modifiedArgs: currentArgs, output: outputs.join('\n') };
        }
      }
    }

    for (const cmd of this.shellHooks.get(payload.event) ?? []) {
      try {
        const res = await execFileAsync('sh', ['-c', cmd], {
          cwd: payload.cwd || process.cwd(),
          timeout: 30000,
          env: {
            ...process.env,
            FAM_HOOK_EVENT: payload.event,
            FAM_HOOK_TOOL: payload.toolName || '',
          },
        });
        if (res.stdout.trim()) outputs.push(res.stdout.trim());
      } catch (err: unknown) {
        const e = err as { code?: number; stderr?: string; stdout?: string; message?: string };
        if (e.code === 2) {
          return {
            blocked: true,
            reason: (e.stderr || e.stdout || 'Blocked by shell hook').trim(),
            modifiedArgs: currentArgs,
            output: outputs.join('\n'),
          };
        }
        outputs.push((e.stderr || e.message || '').trim());
      }
    }

    return {
      blocked: false,
      modifiedArgs: currentArgs,
      output: outputs.length > 0 ? outputs.join('\n') : undefined,
    };
  }
}
