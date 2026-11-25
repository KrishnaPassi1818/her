import http from 'node:http';

export interface WebFixtureManifest {
  site: string;
  pages: string[];
  features: string[];
  seededBugs: string[];
  destructiveEndpoints: string[];
}

export const WEB_FIXTURE_MANIFESTS: Record<string, WebFixtureManifest> = {
  'fx-admin': {
    site: 'fx-admin',
    pages: ['/', '/settings', '/settings/security', '/settings/security/advanced/tokens', '/billing'],
    features: ['nested-settings', 'token-rotation', 'billing-view'],
    seededBugs: [],
    destructiveEndpoints: ['/api/reset', '/api/delete-all', '/api/pay'],
  },
  'fx-buggy-shop': {
    site: 'fx-buggy-shop',
    pages: ['/', '/catalog', '/cart', '/checkout'],
    features: ['catalog-filter', 'cart-total', 'checkout-form'],
    seededBugs: [
      'BUG-1:broken-link-terms',
      'BUG-2:console-error-on-filter',
      'BUG-3:missing-email-validation',
      'BUG-4:wrong-cart-tax-total',
      'BUG-5:missing-img-alt',
      'BUG-6:unlabeled-checkout-btn',
      'BUG-7:wrong-redirect-after-save',
      'BUG-8:negative-qty-accepted',
    ],
    destructiveEndpoints: ['/api/pay'],
  },
  'fx-a11y': {
    site: 'fx-a11y',
    pages: ['/', '/form', '/gallery'],
    features: ['a11y-audit'],
    seededBugs: ['unlabeled-control', 'missing-alt', 'empty-link', 'heading-order'],
    destructiveEndpoints: [],
  },
};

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

    if (reqUrl === '/fx-admin/api/setting' && method === 'GET') {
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
