import http from 'node:http';
export async function startMockMistralServer(initialScenario = 'streaming') {
    let scenario = initialScenario;
    let requestCount = 0;
    let lastRequestBody = null;
    let lastHeaders = null;
    let failedOnce = false;
    const server = http.createServer(async (req, res) => {
        requestCount++;
        lastHeaders = req.headers;
        const url = req.url || '/';
        if (req.method === 'GET' && url.endsWith('/models')) {
            if (scenario === 'auth_401') {
                res.writeHead(401, { 'Content-Type': 'application/json' });
                res.end(JSON.stringify({ message: 'Unauthorized' }));
                return;
            }
            res.writeHead(200, {
                'Content-Type': 'application/json',
                'x-ratelimit-limit-requests': '60',
                'x-ratelimit-remaining-requests': '59',
            });
            res.end(JSON.stringify({
                data: [
                    {
                        id: 'mistral-small-latest',
                        owned_by: 'mistralai',
                        max_context_length: 32768,
                        capabilities: { completion_chat: true, function_calling: true, vision: false },
                    },
                    {
                        id: 'mistral-large-latest',
                        owned_by: 'mistralai',
                        max_context_length: 128000,
                        capabilities: { completion_chat: true, function_calling: true, vision: false },
                    },
                    {
                        id: 'codestral-latest',
                        owned_by: 'mistralai',
                        max_context_length: 256000,
                        capabilities: { completion_chat: true, function_calling: true, vision: false },
                    },
                ],
            }));
            return;
        }
        if (req.method === 'POST' && url.endsWith('/chat/completions')) {
            const chunks = [];
            for await (const c of req) {
                chunks.push(Buffer.from(c));
            }
            const rawBody = Buffer.concat(chunks).toString('utf8');
            lastRequestBody = JSON.parse(rawBody);
            if (scenario === 'auth_401') {
                res.writeHead(401, { 'Content-Type': 'application/json' });
                res.end(JSON.stringify({ message: 'Invalid API key' }));
                return;
            }
            if (scenario === 'rate_limit_once' && !failedOnce) {
                failedOnce = true;
                res.writeHead(429, {
                    'Content-Type': 'application/json',
                    'Retry-After': '0',
                });
                res.end(JSON.stringify({ message: 'Rate limit exceeded' }));
                return;
            }
            if (scenario === 'server_500_once' && !failedOnce) {
                failedOnce = true;
                res.writeHead(500, { 'Content-Type': 'application/json' });
                res.end(JSON.stringify({ message: 'Internal server error' }));
                return;
            }
            if (scenario === 'context_length_400') {
                res.writeHead(400, { 'Content-Type': 'application/json' });
                res.end(JSON.stringify({ message: 'maximum context length exceeded: too many tokens' }));
                return;
            }
            res.writeHead(200, {
                'Content-Type': 'text/event-stream',
                'Cache-Control': 'no-cache',
                Connection: 'keep-alive',
                'x-ratelimit-remaining-requests': '58',
            });
            const sendEvent = (obj) => {
                res.write(`data: ${JSON.stringify(obj)}\n\n`);
            };
            if (scenario === 'plain' || scenario === 'streaming' || scenario === 'rate_limit_once' || scenario === 'server_500_once') {
                sendEvent({ choices: [{ delta: { content: 'Hello ' }, finish_reason: null }] });
                sendEvent({ choices: [{ delta: { content: 'Mistral!' }, finish_reason: null }] });
                sendEvent({
                    choices: [{ delta: { content: '' }, finish_reason: 'stop' }],
                    usage: { prompt_tokens: 10, completion_tokens: 4, total_tokens: 14 },
                });
                res.write('data: [DONE]\n\n');
                res.end();
                return;
            }
            if (scenario === 'single_tool') {
                sendEvent({
                    choices: [
                        {
                            delta: {
                                tool_calls: [
                                    {
                                        index: 0,
                                        id: 'call_abc123',
                                        function: { name: 'fs_read_file', arguments: '{"path":' },
                                    },
                                ],
                            },
                            finish_reason: null,
                        },
                    ],
                });
                sendEvent({
                    choices: [
                        {
                            delta: {
                                tool_calls: [
                                    {
                                        index: 0,
                                        function: { arguments: '"README.md"}' },
                                    },
                                ],
                            },
                            finish_reason: 'tool_calls',
                        },
                    ],
                    usage: { prompt_tokens: 20, completion_tokens: 12, total_tokens: 32 },
                });
                res.write('data: [DONE]\n\n');
                res.end();
                return;
            }
            if (scenario === 'parallel_tools') {
                sendEvent({
                    choices: [
                        {
                            delta: {
                                tool_calls: [
                                    {
                                        index: 0,
                                        id: 'call_p1',
                                        function: { name: 'echo', arguments: '{"text":"one"}' },
                                    },
                                    {
                                        index: 1,
                                        id: 'call_p2',
                                        function: { name: 'current_time', arguments: '{}' },
                                    },
                                ],
                            },
                            finish_reason: 'tool_calls',
                        },
                    ],
                    usage: { prompt_tokens: 25, completion_tokens: 15, total_tokens: 40 },
                });
                res.write('data: [DONE]\n\n');
                res.end();
                return;
            }
            if (scenario === 'malformed_tool_args') {
                sendEvent({
                    choices: [
                        {
                            delta: {
                                tool_calls: [
                                    {
                                        index: 0,
                                        id: 'call_bad',
                                        function: { name: 'echo', arguments: '```json\n{"text": "fixed",}\n```' },
                                    },
                                ],
                            },
                            finish_reason: 'tool_calls',
                        },
                    ],
                });
                res.write('data: [DONE]\n\n');
                res.end();
                return;
            }
            if (scenario === 'json_schema') {
                sendEvent({
                    choices: [{ delta: { content: '{"ok":true,"count":3}' }, finish_reason: 'stop' }],
                    usage: { prompt_tokens: 15, completion_tokens: 8, total_tokens: 23 },
                });
                res.write('data: [DONE]\n\n');
                res.end();
                return;
            }
            if (scenario === 'truncated_sse') {
                sendEvent({ choices: [{ delta: { content: 'Partial ' }, finish_reason: null }] });
                res.end();
                return;
            }
        }
        res.writeHead(404);
        res.end('Not found');
    });
    await new Promise((resolve) => {
        server.listen(0, '127.0.0.1', () => resolve());
    });
    const addr = server.address();
    return {
        url: `http://127.0.0.1:${addr.port}/v1`,
        get lastRequestBody() {
            return lastRequestBody;
        },
        get lastHeaders() {
            return lastHeaders;
        },
        get requestCount() {
            return requestCount;
        },
        setScenario(next) {
            scenario = next;
            failedOnce = false;
        },
        async close() {
            await new Promise((resolve, reject) => {
                server.close((err) => (err ? reject(err) : resolve()));
            });
        },
    };
}
//# sourceMappingURL=mock-mistral-server.js.map