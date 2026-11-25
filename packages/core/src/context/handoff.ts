import type { Message, ModelAdapter } from '@fam/shared';

export interface HandoffPacket {
  generation: number;
  goal: string;
  facts: string[];
  decisions: string[];
  modifiedFiles: string[];
  openTodos: string[];
  failedApproaches: string[];
  needleFacts: string[];
  summary: string;
  createdAt: string;
}

export function shouldTriggerHandoff(
  usedTokens: number,
  maxCtx: number,
  thresholdRatio = 0.7,
): boolean {
  if (maxCtx <= 0) return false;
  return usedTokens / maxCtx >= thresholdRatio;
}

export interface BuildHandoffOptions {
  generation: number;
  goal: string;
  messages: Message[];
  modifiedFiles?: string[];
  openTodos?: string[];
  failedApproaches?: string[];
  needleFacts?: string[];
  compactorAdapter?: ModelAdapter;
}

/**
 * Deterministic fallback snapshot builder when no compactor model is available
 * or when structured compaction fails.
 */
export function buildDeterministicSnapshot(options: BuildHandoffOptions): HandoffPacket {
  const userFacts = options.messages
    .filter((m) => m.role === 'user')
    .slice(0, 4)
    .map((m) => m.content.slice(0, 200));

  const recentAssistant = options.messages
    .filter((m) => m.role === 'assistant' && m.content.trim().length > 0)
    .slice(-2)
    .map((m) => m.content.slice(0, 250));

  return {
    generation: options.generation,
    goal: options.goal,
    facts: userFacts,
    decisions: recentAssistant,
    modifiedFiles: options.modifiedFiles ?? [],
    openTodos: options.openTodos ?? [],
    failedApproaches: options.failedApproaches ?? [],
    needleFacts: options.needleFacts ?? [],
    summary: `Handoff gen ${options.generation}: goal="${options.goal.slice(0, 120)}". Preserved ${options.needleFacts?.length ?? 0} needle fact(s) and ${options.openTodos?.length ?? 0} open todo(s).`,
    createdAt: new Date().toISOString(),
  };
}

const HANDOFF_JSON_SCHEMA: Record<string, unknown> = {
  type: 'object',
  properties: {
    facts: { type: 'array', items: { type: 'string' } },
    decisions: { type: 'array', items: { type: 'string' } },
    summary: { type: 'string' },
  },
  required: ['facts', 'decisions', 'summary'],
};

/**
 * Builds a HandoffPacket using the CPU Qwen compactor when provided,
 * falling back cleanly to a deterministic snapshot on error.
 */
export async function buildHandoffPacket(options: BuildHandoffOptions): Promise<HandoffPacket> {
  const fallback = buildDeterministicSnapshot(options);
  if (!options.compactorAdapter) {
    return fallback;
  }

  try {
    const transcriptSnippet = options.messages
      .slice(-10)
      .map((m) => `[${m.role}]: ${m.content.slice(0, 300)}`)
      .join('\n');

    let raw = '';
    for await (const chunk of options.compactorAdapter.chat({
      messages: [
        {
          role: 'system',
          content:
            'Summarize the session into JSON with keys: facts (string[]), decisions (string[]), summary (string). Keep all needle facts.',
        },
        {
          role: 'user',
          content: `Goal: ${options.goal}\nNeedle facts: ${(options.needleFacts ?? []).join('; ')}\nTranscript:\n${transcriptSnippet}`,
        },
      ],
      jsonSchema: HANDOFF_JSON_SCHEMA,
      temperature: 0,
      maxTokens: 400,
    })) {
      raw += chunk.delta;
    }

    const parsed = JSON.parse(raw) as {
      facts?: unknown;
      decisions?: unknown;
      summary?: unknown;
    };

    return {
      ...fallback,
      facts: Array.isArray(parsed.facts) ? parsed.facts.map(String) : fallback.facts,
      decisions: Array.isArray(parsed.decisions) ? parsed.decisions.map(String) : fallback.decisions,
      summary: typeof parsed.summary === 'string' && parsed.summary.trim() ? parsed.summary : fallback.summary,
    };
  } catch {
    return fallback;
  }
}

export function formatHandoffSeedMessages(packet: HandoffPacket): Message[] {
  const lines = [
    `[CONTEXT HANDOFF — Generation ${packet.generation}]`,
    `Goal: ${packet.goal}`,
    `Summary: ${packet.summary}`,
  ];
  if (packet.needleFacts.length > 0) {
    lines.push(`Critical Facts: ${packet.needleFacts.join(' | ')}`);
  }
  if (packet.modifiedFiles.length > 0) {
    lines.push(`Modified Files: ${packet.modifiedFiles.join(', ')}`);
  }
  if (packet.openTodos.length > 0) {
    lines.push(`Open Todos: ${packet.openTodos.join('; ')}`);
  }
  if (packet.failedApproaches.length > 0) {
    lines.push(`Failed Approaches (do not repeat): ${packet.failedApproaches.join('; ')}`);
  }
  return [{ role: 'user', content: lines.join('\n') }];
}
