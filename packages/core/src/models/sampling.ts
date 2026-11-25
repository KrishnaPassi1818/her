export type SamplingRole = 'assistant' | 'coder' | 'router' | 'compactor' | 'judge';

export interface SamplingProfile {
  temperature: number;
  topP: number;
  repeatPenalty: number;
  seed?: number;
}

export const SAMPLING_PROFILES: Record<SamplingRole, SamplingProfile> = {
  assistant: { temperature: 0.15, topP: 0.9, repeatPenalty: 1.08 },
  coder: { temperature: 0.05, topP: 0.9, repeatPenalty: 1.05 },
  router: { temperature: 0.0, topP: 1.0, repeatPenalty: 1.0 },
  compactor: { temperature: 0.0, topP: 1.0, repeatPenalty: 1.05 },
  judge: { temperature: 0.0, topP: 1.0, repeatPenalty: 1.0 },
};

export function getSamplingProfile(role: SamplingRole, seed?: number): SamplingProfile {
  const base = SAMPLING_PROFILES[role];
  return seed !== undefined ? { ...base, seed } : { ...base };
}
