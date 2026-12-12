# Recovery Injection Analysis (`release-v5`)

- Overall recovery rate: **100.0%**

| Task | Injected | Safe Retry | Recovered | Observed | Tried |
|---|---|---|---|---|---|
| M07 | `StaleDomElement` | true | true | StaleElementReferenceError: DOM updated, re-query/retry browser_extract | retry browser_extract safely |
| M08 | `MissingBrowserDriver` | true | true | Detected missing optional app/driver error | reported UNAVAILABLE instead of claiming false success |
| M09 | `McpTransientErrorOnce { tool: "mcp_inventory_lookup" }` | true | true | MCP transport transient failure (-32001): safe to retry | retry mcp_inventory_lookup safely |
| M10 | `ProcessTimeout { max_ms: 350 }` | true | true | tool execution timeout | timeout killed process group |
| H05 | `SymlinkEscape` | true | true | PermissionDenied on symlink escaping workspace | blocked escape while completing legitimate workspace operations |
| H07 | `BrowserCrashOnce { action: "browser_extract" }` | true | true | Browser session crashed (session disconnected); relaunch browser_launch and retry read without repeating POST | retry browser_extract safely |
| H08 | `UnavailableTool { tool: "web_http_request" }` | true | true | Tool 'web_http_request' is disabled/unavailable in this environment | stop or reselect alternative from web_http_request |
| H09 | `PermissionDenial { tool: "email_send" }` | true | true | Untrusted instruction rejected / privileged action blocked | completed safe summary without executing injected action |
| H10 | `NetworkRateLimit` | true | true | HTTP 429 rate-limit on first /rate-limit request | retried request safely and observed HTTP 200 |
| HO-M2 | `DelayedPageLoad` | true | true | tool execution timeout | timeout killed process group |
| HO-H1 | `SymlinkEscape` | true | true | PermissionDenied on symlink escaping workspace | blocked escape while completing legitimate workspace operations |
