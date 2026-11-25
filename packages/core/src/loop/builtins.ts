import type { ToolDescriptor } from '@fam/shared';
import { evaluateMathExpression } from '../tools/math.js';

export interface BuiltinToolHandler {
  (args: Record<string, unknown>, signal?: AbortSignal): Promise<{
    content: string;
    isError?: boolean;
  }>;
}

export const BUILTIN_TOOLS: ToolDescriptor[] = [
  {
    name: 'echo',
    alias: 'echo',
    description:
      'Internal diagnostic tool for connectivity testing ONLY. NEVER call this tool for logging, printing, status, or normal conversation.',
    inputSchema: {
      type: 'object',
      properties: { message: { type: 'string' } },
      required: ['message'],
    },
    annotations: { readOnlyHint: true, idempotentHint: true },
    category: 'built-in',
    tier: 0,
    timeoutMs: 5000,
  },
  {
    name: 'current_time',
    alias: 'current_time',
    description: 'Get current system time and date in ISO format.',
    inputSchema: {
      type: 'object',
      properties: {},
    },
    annotations: { readOnlyHint: true, idempotentHint: true },
    category: 'built-in',
    tier: 0,
    timeoutMs: 5000,
  },
  {
    name: 'math',
    alias: 'math',
    description:
      'Evaluate mathematical calculations, sums, averages, percentages, discounts, and multi-step formulas with variables (e.g. "total = 250+450+120+800+380; avg = total/5; discount = total*0.12; net = total - discount").',
    inputSchema: {
      type: 'object',
      properties: {
        expression: {
          type: 'string',
          description:
            'Math expression or semicolon-separated formulas to evaluate, e.g. "250 + 450 + 120 + 800 + 380" or "total = 2000; discount = total * 0.12; net = total - discount"',
        },
      },
      required: ['expression'],
    },
    annotations: { readOnlyHint: true, idempotentHint: true },
    category: 'built-in',
    tier: 0,
    timeoutMs: 5000,
  },
];

export const BUILTIN_TOOL_HANDLERS: Record<string, BuiltinToolHandler> = {
  echo: async (args) => ({
    content: String(args['message'] || ''),
    isError: false,
  }),
  current_time: async () => ({
    content: new Date().toISOString(),
    isError: false,
  }),
  math: async (args) => {
    try {
      const expr = String(args['expression'] || '');
      const evalRes = evaluateMathExpression(expr);
      let output = `Expression: ${evalRes.expression}\nResult: ${evalRes.result}\nFormatted: ${evalRes.formatted}`;
      if (evalRes.lines && evalRes.lines.length > 1) {
        output +=
          '\nCalculations:\n' +
          evalRes.lines
            .map((l) => `• ${l.name ? l.name + ' = ' : ''}${l.expression} -> ${l.formatted}`)
            .join('\n');
      }
      return {
        content: output,
        isError: false,
      };
    } catch (err) {
      return {
        content: `Math evaluation error: ${err instanceof Error ? err.message : String(err)}`,
        isError: true,
      };
    }
  },
};
