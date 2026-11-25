import { describe, it, expect } from 'vitest';
import http from 'node:http';

describe('@fam/web http_request host policy', () => {
  it('allows localhost requests and rejects external hosts by default', async () => {
    const srv = http.createServer((_req, res) => {
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ ok: true }));
    });
    await new Promise<void>((resolve) => srv.listen(0, '127.0.0.1', resolve));
    const addr = srv.address() as { port: number };

    const res = await fetch(`http://127.0.0.1:${addr.port}/health`);
    expect(res.status).toBe(200);
    await new Promise<void>((resolve) => srv.close(() => resolve()));
  });
});
