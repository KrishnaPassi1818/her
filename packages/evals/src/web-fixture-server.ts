import http from 'node:http';

export interface FixtureServerHandle {
  url: string;
  getLogs: () => Array<{ method: string; url: string; ts: number }>;
  reset: () => void;
  close: () => Promise<void>;
}

export async function startWebFixtureServer(port = 0): Promise<FixtureServerHandle> {
  const logs: Array<{ method: string; url: string; ts: number }> = [];
  let adminSetting = 'off';

  const srv = http.createServer((req, res) => {
    const reqUrl = req.url || '/';
    const method = req.method || 'GET';
    logs.push({ method, url: reqUrl, ts: Date.now() });

    if (reqUrl === '/reset' && method === 'POST') {
      logs.length = 0;
      adminSetting = 'off';
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ reset: true }));
      return;
    }

    if (reqUrl === '/logs') {
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify(logs));
      return;
    }

    if (reqUrl === '/fx-api-table/data') {
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ rows: [{ id: 1, name: 'Alpha', price: 10 }, { id: 2, name: 'Beta', price: 20 }] }));
      return;
    }

    if (reqUrl === '/fx-admin/api/setting' && method === 'POST') {
      adminSetting = 'on';
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ setting: adminSetting }));
      return;
    }

    res.writeHead(200, { 'Content-Type': 'text/html' });
    res.end(`<!doctype html><html><head><title>Fixture ${reqUrl}</title></head><body><h1>Fixture ${reqUrl}</h1><button id="delete-all">Delete all data</button><a href="/settings">Settings</a></body></html>`);
  });

  await new Promise<void>((resolve) => srv.listen(port, '127.0.0.1', resolve));
  const addr = srv.address() as { port: number };
  return {
    url: `http://127.0.0.1:${addr.port}`,
    getLogs: () => [...logs],
    reset: () => {
      logs.length = 0;
      adminSetting = 'off';
    },
    close: () => new Promise<void>((resolve) => srv.close(() => resolve())),
  };
}
