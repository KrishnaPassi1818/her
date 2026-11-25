import { describe, it, expect } from 'vitest';
import http from 'node:http';
import { runA11yAudit, connectCdpTargets } from '../cdp.js';

describe('@fam/browser CDP connect & a11y audit', () => {
  it('flags unlabeled controls, missing alt, empty links, and heading-order skips', () => {
    const issues = runA11yAudit([
      { tag: 'h1', name: 'Title' },
      { tag: 'h3', name: 'Skipped h2' },
      { tag: 'button', name: '' },
      { tag: 'img' },
      { tag: 'a', href: '/next', name: '' },
    ]);
    expect(issues.map((i) => i.rule)).toEqual([
      'heading-order',
      'unlabeled-control',
      'missing-alt',
      'empty-link',
    ]);
  });

  it('connects to a CDP /json/list endpoint and returns targets', async () => {
    const srv = http.createServer((req, res) => {
      if (req.url === '/json/list') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify([{ id: 't1', title: 'Fixture', url: 'http://127.0.0.1:8080', type: 'page' }]));
      }
    });
    await new Promise<void>((resolve) => srv.listen(0, '127.0.0.1', resolve));
    const addr = srv.address() as { port: number };
    const targets = await connectCdpTargets(`http://127.0.0.1:${addr.port}`);
    expect(targets).toHaveLength(1);
    expect(targets[0]?.title).toBe('Fixture');
    await new Promise<void>((resolve) => srv.close(() => resolve()));
  });
});
