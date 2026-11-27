import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { describe, it, expect } from 'vitest';

const require = createRequire(import.meta.url);
const { DatabaseSync } = require('node:sqlite');

const ORACLE_ROOT = path.resolve(process.cwd(), 'tests/oracle');

describe('Phase 0 Parity Oracle Integrity', () => {
  it('has >= 40 valid golden transcript JSONL files', () => {
    const goldenDir = path.join(ORACLE_ROOT, 'golden');
    const files = fs.readdirSync(goldenDir).filter((f) => f.endsWith('.jsonl')).sort();
    expect(files.length).toBeGreaterThanOrEqual(40);

    for (const file of files) {
      const lines = fs
        .readFileSync(path.join(goldenDir, file), 'utf-8')
        .trim()
        .split('\n')
        .filter(Boolean);
      expect(lines.length).toBeGreaterThanOrEqual(2);
      const meta = JSON.parse(lines[0]!) as { kind: string; id: string; slug: string };
      expect(meta.kind).toBe('meta');
      expect(typeof meta.id).toBe('string');
      expect(typeof meta.slug).toBe('string');
      for (const line of lines.slice(1)) {
        const ev = JSON.parse(line) as { kind: string };
        expect(typeof ev.kind).toBe('string');
      }
    }
  });

  it('has valid tool oracle JSON files', () => {
    const toolsDir = path.join(ORACLE_ROOT, 'tools');
    const files = fs.readdirSync(toolsDir).filter((f) => f.endsWith('.json'));
    expect(files.length).toBeGreaterThanOrEqual(5);

    for (const file of files) {
      const parsed = JSON.parse(fs.readFileSync(path.join(toolsDir, file), 'utf-8')) as {
        tool: string;
        cases: Array<{ name: string; input: unknown; output: unknown }>;
      };
      expect(typeof parsed.tool).toBe('string');
      expect(Array.isArray(parsed.cases)).toBe(true);
      expect(parsed.cases.length).toBeGreaterThan(0);
    }
  });

  it('has valid SQLite memory DB and config/trace data oracles', () => {
    const dbPath = path.join(ORACLE_ROOT, 'data/memory.sqlite');
    expect(fs.existsSync(dbPath)).toBe(true);
    const db = new DatabaseSync(dbPath, { readOnly: true });
    const countRow = db.prepare('SELECT COUNT(*) as c FROM memory').get() as { c: number };
    expect(countRow.c).toBe(2);
    const metaRow = db
      .prepare("SELECT value FROM memory_meta WHERE key = 'embedding_model'")
      .get() as { value: string };
    expect(metaRow.value).toBe('nomic-embed-text');
    db.close();

    expect(fs.existsSync(path.join(ORACLE_ROOT, 'data/effective-config.json'))).toBe(true);
    expect(fs.existsSync(path.join(ORACLE_ROOT, 'data/traces/sess_oracle_1/run_oracle_1.jsonl'))).toBe(true);
  });
});
