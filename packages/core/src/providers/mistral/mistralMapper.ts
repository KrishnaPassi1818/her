import type { ChatChunk, ChatUsage, Message, ToolCall, ToolDescriptor } from '@fam/shared';

export interface MistralToolCall {
  id: string;
  type: 'function';
  function: {
    name: string;
    arguments: string;
  };
}

export interface MistralMessage {
  role: 'system' | 'user' | 'assistant' | 'tool';
  content: string | Array<{ type: 'text'; text: string } | { type: 'image_url'; image_url: { url: string } }> | null;
  tool_calls?: MistralToolCall[];
  tool_call_id?: string;
  name?: string;
}

export interface MistralToolDefinition {
  type: 'function';
  function: {
    name: string;
    description: string;
    parameters: Record<string, unknown>;
  };
}

const MISTRAL_FN_NAME_REGEX = /^[a-zA-Z0-9_-]{1,64}$/;

/**
 * Validates and deduplicates tool names for Mistral's function-name constraints.
 * Throws if two distinct tools collide after sanitization.
 */
export function validateMistralTools(tools?: ToolDescriptor[]): MistralToolDefinition[] | undefined {
  if (!tools || tools.length === 0) return undefined;

  const seenNames = new Map<string, string>(); // sanitized -> canonical
  const result: MistralToolDefinition[] = [];

  for (const tool of tools) {
    const candidate = tool.alias || tool.name.replace(/[^a-zA-Z0-9_-]/g, '_');
    const validName = MISTRAL_FN_NAME_REGEX.test(candidate)
      ? candidate
      : candidate.replace(/[^a-zA-Z0-9_-]/g, '_').slice(0, 64);

    if (!validName || !MISTRAL_FN_NAME_REGEX.test(validName)) {
      throw new Error(`Invalid Mistral tool name '${candidate}' for tool '${tool.name}'`);
    }

    const existing = seenNames.get(validName);
    if (existing && existing !== tool.name) {
      throw new Error(
        `Mistral tool name collision: '${tool.name}' and '${existing}' both map to '${validName}'`,
      );
    }
    seenNames.set(validName, tool.name);

    result.push({
      type: 'function',
      function: {
        name: validName,
        description: tool.shortDescription || tool.description,
        parameters: tool.inputSchema,
      },
    });
  }

  return result;
}

/**
 * Ensures tool call IDs are non-empty, Mistral-safe, and consistently mapped
 * between assistant tool_calls and subsequent tool result messages, and normalises
 * message ordering (system first, tool messages directly after their assistant call).
 */
export function toMistralMessages(messages: Message[], systemPrompt?: string): MistralMessage[] {
  const idMap = new Map<string, string>();
  let syntheticSeq = 0;

  const normalizeCallId = (rawId: string): string => {
    const existing = idMap.get(rawId);
    if (existing) return existing;
    // Mistral prefers alphanumeric call IDs (often 9 chars, or standard call_xxx)
    const cleaned = rawId.replace(/[^a-zA-Z0-9_-]/g, '');
    const mapped = cleaned.length > 0 ? cleaned.slice(0, 40) : `call_${++syntheticSeq}`;
    idMap.set(rawId, mapped);
    return mapped;
  };

  const out: MistralMessage[] = [];
  if (systemPrompt) {
    out.push({ role: 'system', content: systemPrompt });
  }

  const pendingCallIds = new Set<string>();

  for (const msg of messages) {
    if (msg.role === 'system') {
      if (!systemPrompt) {
        out.push({ role: 'system', content: msg.content });
      }
      continue;
    }

    if (msg.role === 'user') {
      pendingCallIds.clear();
      if (msg.parts && msg.parts.length > 0) {
        const parts: Array<{ type: 'text'; text: string } | { type: 'image_url'; image_url: { url: string } }> = [];
        for (const p of msg.parts) {
          if (p.type === 'text') {
            parts.push({ type: 'text', text: p.text });
          } else if (p.type === 'image') {
            parts.push({
              type: 'image_url',
              image_url: { url: `data:${p.mimeType};base64,${p.data}` },
            });
          }
        }
        out.push({ role: 'user', content: parts });
      } else {
        out.push({ role: 'user', content: msg.content });
      }
      continue;
    }

    if (msg.role === 'assistant') {
      pendingCallIds.clear();
      const toolCalls: MistralToolCall[] | undefined = msg.toolCalls?.map((tc) => {
        const mappedId = normalizeCallId(tc.id);
        pendingCallIds.add(mappedId);
        return {
          id: mappedId,
          type: 'function',
          function: {
            name: tc.name,
            arguments: JSON.stringify(tc.args ?? {}),
          },
        };
      });

      out.push({
        role: 'assistant',
        content: msg.content || (toolCalls && toolCalls.length > 0 ? '' : ''),
        ...(toolCalls && toolCalls.length > 0 ? { tool_calls: toolCalls } : {}),
      });
      continue;
    }

    if (msg.role === 'tool') {
      const mappedId = normalizeCallId(msg.callId);
      if (!pendingCallIds.has(mappedId)) {
        // Orphaned tool message (e.g. after compaction/trimming): convert to user context note
        // so Mistral API never rejects with invalid tool_call_id ordering.
        out.push({
          role: 'user',
          content: `[Tool result for ${msg.name} (${mappedId})]: ${msg.content}`,
        });
      } else {
        out.push({
          role: 'tool',
          tool_call_id: mappedId,
          name: msg.name,
          content: msg.content,
        });
      }
    }
  }

  return out;
}

/**
 * Safely parse tool-call JSON arguments returned as a string by Mistral,
 * attempting light repair for common LLM formatting quirks (markdown fences, trailing commas).
 */
export function parseMistralToolArgs(rawArgs: string | Record<string, unknown> | undefined): Record<string, unknown> {
  if (!rawArgs) return {};
  if (typeof rawArgs === 'object' && !Array.isArray(rawArgs)) {
    return rawArgs;
  }
  const str = String(rawArgs).trim();
  if (!str) return {};

  try {
    const parsed = JSON.parse(str);
    return typeof parsed === 'object' && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : { value: parsed };
  } catch {
    // Attempt light repair: strip markdown code fences & trailing commas
    const stripped = str
      .replace(/^```(?:json)?\s*/i, '')
      .replace(/\s*```$/i, '')
      .replace(/,\s*([}\]])/g, '$1')
      .trim();
    try {
      const repaired = JSON.parse(stripped);
      return typeof repaired === 'object' && repaired !== null && !Array.isArray(repaired)
        ? (repaired as Record<string, unknown>)
        : { value: repaired };
    } catch {
      return { raw: str };
    }
  }
}

export interface AccumulatedToolCall {
  id: string;
  name: string;
  argumentsBuffer: string;
}

export class MistralStreamAssembler {
  private readonly calls = new Map<number, AccumulatedToolCall>();
  private fallbackCounter = 0;

  public processSsePayload(payload: Record<string, unknown>): ChatChunk | null {
    const choices = payload['choices'] as
      | Array<{
          delta?: {
            content?: string | null;
            tool_calls?: Array<{
              index?: number;
              id?: string;
              function?: { name?: string; arguments?: string };
            }>;
          };
          message?: {
            content?: string | null;
            tool_calls?: Array<{
              id?: string;
              function?: { name?: string; arguments?: string };
            }>;
          };
          finish_reason?: string | null;
        }>
      | undefined;

    const usageRaw = payload['usage'] as
      | { prompt_tokens?: number; completion_tokens?: number; total_tokens?: number }
      | undefined;

    const usage: ChatUsage | undefined = usageRaw
      ? {
          promptTokens: usageRaw.prompt_tokens,
          completionTokens: usageRaw.completion_tokens,
          totalTokens: usageRaw.total_tokens,
        }
      : undefined;

    const choice = choices?.[0];
    const deltaText = choice?.delta?.content ?? choice?.message?.content ?? '';

    const deltaToolCalls = choice?.delta?.tool_calls;
    if (deltaToolCalls && deltaToolCalls.length > 0) {
      for (const dtc of deltaToolCalls) {
        const idx = dtc.index ?? 0;
        const existing = this.calls.get(idx) ?? {
          id: dtc.id || `call_mistral_${++this.fallbackCounter}`,
          name: '',
          argumentsBuffer: '',
        };
        if (dtc.id) existing.id = dtc.id;
        if (dtc.function?.name) existing.name += dtc.function.name;
        if (dtc.function?.arguments) existing.argumentsBuffer += dtc.function.arguments;
        this.calls.set(idx, existing);
      }
    }

    const msgToolCalls = choice?.message?.tool_calls;
    if (msgToolCalls && msgToolCalls.length > 0) {
      msgToolCalls.forEach((mtc, idx) => {
        this.calls.set(idx, {
          id: mtc.id || `call_mistral_${++this.fallbackCounter}`,
          name: mtc.function?.name || '',
          argumentsBuffer: mtc.function?.arguments || '',
        });
      });
    }

    const rawFinish = choice?.finish_reason;
    let finishReason: ChatChunk['finishReason'];
    let finalizedCalls: ToolCall[] | undefined;

    if (rawFinish) {
      if (rawFinish === 'tool_calls' || this.calls.size > 0) {
        finishReason = 'tool_calls';
        finalizedCalls = this.flushToolCalls();
      } else if (rawFinish === 'length') {
        finishReason = 'length';
      } else {
        finishReason = 'stop';
      }
    }

    if (!deltaText && !finalizedCalls && !usage && !finishReason) {
      return null;
    }

    return {
      delta: deltaText,
      ...(finalizedCalls && finalizedCalls.length > 0 ? { toolCalls: finalizedCalls } : {}),
      ...(usage ? { usage } : {}),
      ...(finishReason ? { finishReason } : {}),
    };
  }

  public flushToolCalls(): ToolCall[] {
    if (this.calls.size === 0) return [];
    const sorted = Array.from(this.calls.entries())
      .sort(([a], [b]) => a - b)
      .map(([, acc]) => ({
        id: acc.id,
        name: acc.name,
        args: parseMistralToolArgs(acc.argumentsBuffer),
      }));
    this.calls.clear();
    return sorted;
  }
}
