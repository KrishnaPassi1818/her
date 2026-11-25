import http from 'node:http';
export type MockMistralScenario = 'plain' | 'streaming' | 'single_tool' | 'parallel_tools' | 'malformed_tool_args' | 'json_schema' | 'auth_401' | 'rate_limit_once' | 'server_500_once' | 'context_length_400' | 'truncated_sse';
export interface MockMistralServerHandle {
    url: string;
    lastRequestBody: Record<string, unknown> | null;
    lastHeaders: http.IncomingHttpHeaders | null;
    requestCount: number;
    setScenario(scenario: MockMistralScenario): void;
    close(): Promise<void>;
}
export declare function startMockMistralServer(initialScenario?: MockMistralScenario): Promise<MockMistralServerHandle>;
//# sourceMappingURL=mock-mistral-server.d.ts.map