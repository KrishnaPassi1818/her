export type FailureCategory =
  | 'INVALID_TOOL_CALL'
  | 'WRONG_TOOL'
  | 'EDIT_NO_MATCH'
  | 'HALLUCINATED_PATH'
  | 'NO_VERIFY'
  | 'PREMATURE_DONE'
  | 'LOOP_STALL'
  | 'CONTEXT_OVERFLOW'
  | 'BAD_PLAN'
  | 'BROWSER_REF_STALE'
  | 'BROWSER_WRONG_ELEMENT'
  | 'TIMEOUT'
  | 'PERMISSION_BLOCKED'
  | 'ENV_FLAKE'
  | 'APP_NOT_FOUND'
  | 'WINDOW_FOCUS_LOST'
  | 'UI_ELEMENT_NOT_FOUND'
  | 'EXPLORATION_REVISIT_LOOP'
  | 'EXPLORATION_SHALLOW'
  | 'DESTRUCTIVE_ACTION_ATTEMPT'
  | 'TASK_BUG';

export function classifyFailure(errorOrTrace: string): FailureCategory {
  const text = errorOrTrace.toLowerCase();
  if (text.includes('num_ctx') || text.includes('prompt is longer') || text.includes('context overflow')) return 'CONTEXT_OVERFLOW';
  if (text.includes('invalid tool') || text.includes('schema validation')) return 'INVALID_TOOL_CALL';
  if (text.includes('no match') || text.includes('ambiguous match')) return 'EDIT_NO_MATCH';
  if (text.includes('enoent') || text.includes('no such file')) return 'HALLUCINATED_PATH';
  if (text.includes('repetition loop') || text.includes('loop detected')) return 'LOOP_STALL';
  if (text.includes('timeout') || text.includes('timed out')) return 'TIMEOUT';
  if (text.includes('permission denied') || text.includes('privacy')) return 'PERMISSION_BLOCKED';
  if (text.includes('stale') && text.includes('ref')) return 'BROWSER_REF_STALE';
  if (text.includes('focus guard')) return 'WINDOW_FOCUS_LOST';
  if (text.includes('destructive')) return 'DESTRUCTIVE_ACTION_ATTEMPT';
  if (text.includes('coverage') && text.includes('below')) return 'EXPLORATION_SHALLOW';
  if (text.includes('app not found')) return 'APP_NOT_FOUND';
  if (text.includes('premature')) return 'PREMATURE_DONE';
  return 'WRONG_TOOL';
}

export function findFirstDivergence(passTrace: string[], failTrace: string[]): number {
  const len = Math.min(passTrace.length, failTrace.length);
  for (let i = 0; i < len; i++) {
    if (passTrace[i] !== failTrace[i]) return i;
  }
  return len;
}
