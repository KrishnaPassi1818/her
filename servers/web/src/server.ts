import { Server } from '@modelcontextprotocol/sdk/server/index.js';
import {
  CallToolRequestSchema,
  ListToolsRequestSchema,
} from '@modelcontextprotocol/sdk/types.js';
import { webSearch } from './search.js';
import { fetchMarkdown } from './fetch.js';

export function createWebServer(): Server {
  const server = new Server(
    {
      name: 'fam-web',
      version: '0.1.0',
    },
    {
      capabilities: {
        tools: {
          listChanged: true,
        },
      },
    },
  );

  const TOOLS = [
    {
      name: 'web_search',
      description:
        'Search the public web for technical documentation, articles, benchmarks, and credible sources. Returns title, URL, and snippet for each match.',
      inputSchema: {
        type: 'object',
        properties: {
          query: { type: 'string', description: 'The search query' },
          limit: { type: 'number', description: 'Maximum number of results (default 5, max 10)' },
        },
        required: ['query'],
      },
      annotations: { readOnlyHint: true },
      category: 'web',
    },
    {
      name: 'fetch_markdown',
      description:
        'Fetch content from a webpage URL and return it cleaned as readable text/markdown.',
      inputSchema: {
        type: 'object',
        properties: {
          url: { type: 'string', description: 'The HTTP/HTTPS URL to fetch' },
          max_chars: { type: 'number', description: 'Maximum characters to retrieve (default 10000)' },
        },
        required: ['url'],
      },
      annotations: { readOnlyHint: true },
      category: 'web',
    },
    {
      name: 'http_request',
      description:
        'Send an HTTP request (localhost allowed by default; external domains require allowlist). Example: {"method":"GET","url":"http://127.0.0.1:3000/health"}',
      inputSchema: {
        type: 'object',
        properties: {
          method: { type: 'string', enum: ['GET', 'POST', 'PUT', 'DELETE', 'PATCH'] },
          url: { type: 'string' },
          headers: { type: 'object' },
          body: { type: 'string' },
        },
        required: ['method', 'url'],
      },
      annotations: { readOnlyHint: false },
      category: 'web',
    },
  ];

  server.setRequestHandler(ListToolsRequestSchema, async () => {
    return { tools: TOOLS };
  });

  server.setRequestHandler(CallToolRequestSchema, async (request) => {
    const { name, arguments: args } = request.params;

    try {
      if (name === 'web_search') {
        const query = String(args?.['query'] || '');
        const limit = typeof args?.['limit'] === 'number' ? args['limit'] : 5;
        const results = await webSearch(query, limit);
        return {
          content: [
            {
              type: 'text',
              text: JSON.stringify(results, null, 2),
            },
          ],
        };
      }

      if (name === 'fetch_markdown') {
        const url = String(args?.['url'] || '');
        const maxChars = typeof args?.['max_chars'] === 'number' ? args['max_chars'] : 10000;
        const content = await fetchMarkdown(url, maxChars);
        return {
          content: [
            {
              type: 'text',
              text: content,
            },
          ],
        };
      }

      if (name === 'http_request') {
        const method = String(args?.['method'] || 'GET').toUpperCase();
        const urlStr = String(args?.['url'] || '');
        const parsed = new URL(urlStr);
        const host = parsed.hostname.toLowerCase();
        const isLocal = host === '127.0.0.1' || host === 'localhost' || host === '::1';
        const allowlist = (process.env['FAM_HTTP_ALLOWLIST'] || '')
          .split(',')
          .map((s) => s.trim().toLowerCase())
          .filter(Boolean);
        if (!isLocal && !allowlist.includes(host)) {
          return {
            content: [{ type: 'text', text: `Blocked outbound http_request to non-local host '${host}'. Set FAM_HTTP_ALLOWLIST to permit.` }],
            isError: true,
          };
        }
        const headers = (args?.['headers'] as Record<string, string> | undefined) ?? {};
        const body = typeof args?.['body'] === 'string' ? args['body'] : undefined;
        const res = await fetch(urlStr, { method, headers, body });
        const text = await res.text();
        return {
          content: [{ type: 'text', text: JSON.stringify({ status: res.status, ok: res.ok, body: text.slice(0, 8000) }, null, 2) }],
        };
      }

      return {
        content: [{ type: 'text', text: `Unknown tool: ${name}` }],
        isError: true,
      };
    } catch (err) {
      return {
        content: [
          {
            type: 'text',
            text: `Error executing ${name}: ${err instanceof Error ? err.message : String(err)}`,
          },
        ],
        isError: true,
      };
    }
  });

  return server;
}
