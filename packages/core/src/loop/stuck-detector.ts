export type StuckAction = 'continue' | 'reread' | 'replan' | 'narrow_scope' | 'stop';

export interface StuckAssessment {
  stuck: boolean;
  reason?: string;
  action: StuckAction;
  repeatCount: number;
}

/**
 * Tracks recent tool calls and edit targets to detect identical call loops,
 * oscillating edits on the same file, and zero-progress streaks.
 */
export class StuckDetector {
  private readonly callHistory: string[] = [];
  private readonly editHistory: Array<{ path: string; signature: string }> = [];
  private noProgressTurns = 0;

  public recordToolCall(name: string, args: Record<string, unknown>, isError: boolean): void {
    const key = `${name}:${JSON.stringify(args)}`;
    this.callHistory.push(key);
    if (this.callHistory.length > 20) this.callHistory.shift();

    if (
      (name.includes('edit') || name.includes('write') || name.includes('apply_patch')) &&
      typeof args['path'] === 'string'
    ) {
      this.editHistory.push({
        path: args['path'],
        signature: JSON.stringify(args),
      });
      if (this.editHistory.length > 16) this.editHistory.shift();
    }

    if (isError) {
      this.noProgressTurns++;
    } else {
      this.noProgressTurns = 0;
    }
  }

  public assess(): StuckAssessment {
    // 1. Identical consecutive tool calls
    const len = this.callHistory.length;
    if (len >= 2) {
      const last = this.callHistory[len - 1];
      let repeats = 1;
      for (let i = len - 2; i >= 0; i--) {
        if (this.callHistory[i] === last) repeats++;
        else break;
      }
      if (repeats >= 4) {
        return { stuck: true, reason: `Identical tool call repeated ${repeats} times`, action: 'stop', repeatCount: repeats };
      }
      if (repeats === 3) {
        return { stuck: true, reason: `Identical tool call repeated ${repeats} times`, action: 'replan', repeatCount: repeats };
      }
      if (repeats === 2) {
        return { stuck: true, reason: 'Identical tool call repeated twice', action: 'reread', repeatCount: repeats };
      }
    }

    // 2. Oscillating edits (A -> B -> A on same file)
    const eLen = this.editHistory.length;
    if (eLen >= 3) {
      const a = this.editHistory[eLen - 3]!;
      const b = this.editHistory[eLen - 2]!;
      const c = this.editHistory[eLen - 1]!;
      if (a.path === b.path && b.path === c.path && a.signature === c.signature && a.signature !== b.signature) {
        return {
          stuck: true,
          reason: `Oscillating edits detected on ${a.path}`,
          action: 'narrow_scope',
          repeatCount: 3,
        };
      }
    }

    // 3. Consecutive error turns
    if (this.noProgressTurns >= 5) {
      return {
        stuck: true,
        reason: `${this.noProgressTurns} consecutive failed tool turns`,
        action: 'stop',
        repeatCount: this.noProgressTurns,
      };
    }

    return { stuck: false, action: 'continue', repeatCount: 0 };
  }

  public reset(): void {
    this.callHistory.length = 0;
    this.editHistory.length = 0;
    this.noProgressTurns = 0;
  }
}
