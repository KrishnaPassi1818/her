import fs from 'node:fs';
import type { Message } from '@fam/shared';

export interface TurnCheckpoint {
  turn: number;
  messages: Message[];
  fileSnapshots: Record<string, string | null>;
  createdAt: string;
}

/**
 * Snapshots conversation messages and touched file contents per user turn
 * so `/rewind <turn>` restores both files and conversation state.
 */
export class CheckpointManager {
  private readonly checkpoints = new Map<number, TurnCheckpoint>();

  public save(turn: number, messages: Message[], filePaths: string[] = []): TurnCheckpoint {
    const fileSnapshots: Record<string, string | null> = {};
    for (const p of filePaths) {
      fileSnapshots[p] = fs.existsSync(p) ? fs.readFileSync(p, 'utf8') : null;
    }
    const cp: TurnCheckpoint = {
      turn,
      messages: structuredClone(messages),
      fileSnapshots,
      createdAt: new Date().toISOString(),
    };
    this.checkpoints.set(turn, cp);
    return cp;
  }

  public rewind(turn: number): TurnCheckpoint | null {
    const cp = this.checkpoints.get(turn);
    if (!cp) return null;

    for (const [p, content] of Object.entries(cp.fileSnapshots)) {
      if (content === null) {
        if (fs.existsSync(p)) fs.rmSync(p, { force: true });
      } else {
        fs.writeFileSync(p, content, 'utf8');
      }
    }

    for (const key of Array.from(this.checkpoints.keys())) {
      if (key > turn) this.checkpoints.delete(key);
    }

    return structuredClone(cp);
  }

  public list(): TurnCheckpoint[] {
    return Array.from(this.checkpoints.values()).sort((a, b) => a.turn - b.turn);
  }
}
