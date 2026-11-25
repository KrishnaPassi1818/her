import { estimateTokens, type ModelAdapter, type ToolDescriptor } from '@fam/shared';
import { AgentLoop, type ToolExecutionHandler } from './index.js';

export type SubagentType = 'explore' | 'plan' | 'code' | 'test' | 'browser';

export interface SubagentSpawnOptions {
  type: SubagentType;
  prompt: string;
  adapter: ModelAdapter;
  tools?: ToolDescriptor[];
  toolHandlers?: Record<string, ToolExecutionHandler>;
  depth?: number;
  maxDepth?: number;
  maxSteps?: number;
  maxSummaryTokens?: number;
}

export interface SubagentResult {
  type: SubagentType;
  summary: string;
  steps: number;
  totalTokens: number;
  truncated: boolean;
}

export function filterToolsForSubagent(
  type: SubagentType,
  tools: ToolDescriptor[],
): ToolDescriptor[] {
  if (type === 'explore' || type === 'plan') {
    return tools.filter((t) => t.annotations.readOnlyHint === true || t.tier === 0);
  }
  if (type === 'browser') {
    return tools.filter((t) => t.name.startsWith('browser') || t.category === 'browser' || t.tier === 0);
  }
  return tools;
}

/**
 * Runs an isolated subagent sequentially on the local GPU model, enforcing
 * depth limit (default 2) and capping the returned summary to <= 500 tokens.
 */
export async function spawnSubagent(options: SubagentSpawnOptions): Promise<SubagentResult> {
  const depth = options.depth ?? 0;
  const maxDepth = options.maxDepth ?? 2;
  if (depth >= maxDepth) {
    throw new Error(`Subagent depth limit (${maxDepth}) exceeded`);
  }

  const scopedTools = filterToolsForSubagent(options.type, options.tools ?? []);
  const loop = new AgentLoop({
    adapter: options.adapter,
    role: options.type === 'code' || options.type === 'test' ? 'coder' : 'assistant',
    tools: scopedTools,
    toolHandlers: options.toolHandlers,
    maxSteps: options.maxSteps ?? 12,
  });

  let response = '';
  let steps = 0;
  let totalTokens = 0;

  for await (const ev of loop.run([
    {
      role: 'user',
      content: `[Subagent:${options.type}] ${options.prompt}`,
    },
  ])) {
    if (ev.type === 'finish') {
      response = ev.response;
      steps = ev.steps;
      totalTokens = ev.totalTokens;
    }
  }

  const maxTokens = options.maxSummaryTokens ?? 500;
  let summary = response.trim();
  let truncated = false;
  if (estimateTokens(summary) > maxTokens) {
    const maxChars = maxTokens * 4;
    summary = `${summary.slice(0, maxChars)}\n[subagent summary truncated to ${maxTokens} tokens]`;
    truncated = true;
  }

  return {
    type: options.type,
    summary,
    steps,
    totalTokens,
    truncated,
  };
}
