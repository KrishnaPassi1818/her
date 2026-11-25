import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

export interface Task72Definition {
  id: string;
  level: 'I' | 'A';
  category: 'A' | 'B' | 'C' | 'D' | 'E' | 'F' | 'G' | 'H' | 'I';
  split: 'dev' | 'heldout';
  prompt: string;
  requires: string[];
  protectedGlobs: string[];
  budgets: {
    maxSteps: number;
    maxWallMs: number;
  };
  tags: string[];
  nonGating?: boolean;
}

export interface SplitsManifest {
  version: string;
  total: number;
  heldout: string[];
  dev: string[];
  smoke: string[];
}

export function validateTask72(raw: unknown): Task72Definition {
  const t = raw as Partial<Task72Definition>;
  if (!t || typeof t.id !== 'string' || !/^[A-I]\d{1,2}$/.test(t.id)) {
    throw new Error(`Invalid task id: ${String(t?.id)}`);
  }
  if (t.level !== 'I' && t.level !== 'A') {
    throw new Error(`Invalid level for ${t.id}`);
  }
  if (t.split !== 'dev' && t.split !== 'heldout') {
    throw new Error(`Invalid split for ${t.id}`);
  }
  if (typeof t.prompt !== 'string' || t.prompt.length < 5) {
    throw new Error(`Invalid prompt for ${t.id}`);
  }
  return {
    id: t.id,
    level: t.level,
    category: (t.category ?? t.id[0]) as Task72Definition['category'],
    split: t.split,
    prompt: t.prompt,
    requires: Array.isArray(t.requires) ? t.requires : [],
    protectedGlobs: Array.isArray(t.protectedGlobs) ? t.protectedGlobs : [],
    budgets: t.budgets ?? { maxSteps: 25, maxWallMs: 600000 },
    tags: Array.isArray(t.tags) ? t.tags : [],
    ...(t.nonGating ? { nonGating: true } : {}),
  };
}

export function loadSplitsManifest(rootDir: string = process.cwd()): {
  manifest: SplitsManifest;
  sha256: string;
} {
  const splitsPath = path.join(rootDir, 'evals', 'splits.json');
  const raw = fs.readFileSync(splitsPath, 'utf8');
  const sha256 = crypto.createHash('sha256').update(raw).digest('hex');
  const manifest = JSON.parse(raw) as SplitsManifest;
  return { manifest, sha256 };
}

export function load72Tasks(rootDir: string = process.cwd()): Task72Definition[] {
  const tasksDir = path.join(rootDir, 'evals', 'tasks');
  if (!fs.existsSync(tasksDir)) return [];
  const entries = fs.readdirSync(tasksDir, { withFileTypes: true }).filter((d) => d.isDirectory());
  const tasks: Task72Definition[] = [];
  for (const ent of entries) {
    const jsonPath = path.join(tasksDir, ent.name, 'task.json');
    if (fs.existsSync(jsonPath)) {
      const parsed = validateTask72(JSON.parse(fs.readFileSync(jsonPath, 'utf8')));
      tasks.push(parsed);
    }
  }
  return tasks.sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true }));
}
