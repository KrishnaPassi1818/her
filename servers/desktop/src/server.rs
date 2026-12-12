use std::path::PathBuf;

use aanya_platform::safety::DesktopSafetyState;
use aanya_platform::PlatformBackend;
use anyhow::Result;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::protocol::{JsonRpcError, JsonRpcRequest, JsonRpcResponse};
use crate::tools::{all_tool_definitions, dispatch_tool_call_with_state};

pub struct DesktopServer {
    backend: Box<dyn PlatformBackend>,
    apps_toml_path: PathBuf,
    safety: DesktopSafetyState,
}

impl DesktopServer {
    pub fn new(backend: Box<dyn PlatformBackend>, apps_toml_path: PathBuf) -> Self {
        Self {
            backend,
            apps_toml_path,
            safety: DesktopSafetyState::new(),
        }
    }

    pub async fn run_stdio(&self) -> Result<()> {
        let stdin = tokio::io::stdin();
        let mut reader = BufReader::new(stdin);
        let mut stdout = tokio::io::stdout();

        let mut line = String::new();
        while reader.read_line(&mut line).await? > 0 {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                line.clear();
                continue;
            }

            let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
                Ok(r) => r,
                Err(e) => {
                    let err_resp = JsonRpcResponse {
                        jsonrpc: "2.0".into(),
                        id: json!(null),
                        result: None,
                        error: Some(JsonRpcError {
                            code: -32700,
                            message: format!("Parse error: {e}"),
                            data: None,
                        }),
                    };
                    let mut bytes = serde_json::to_vec(&err_resp)?;
                    bytes.push(b'\n');
                    stdout.write_all(&bytes).await?;
                    stdout.flush().await?;
                    line.clear();
                    continue;
                }
            };

            let Some(id) = req.id else {
                line.clear();
                continue;
            };

            let resp = self.handle_request(&req.method, req.params, id);
            let mut bytes = serde_json::to_vec(&resp)?;
            bytes.push(b'\n');
            stdout.write_all(&bytes).await?;
            stdout.flush().await?;

            line.clear();
        }

        Ok(())
    }

    pub fn handle_request(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
        id: serde_json::Value,
    ) -> JsonRpcResponse {
        match method {
            "initialize" => JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: Some(json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {
                        "tools": {
                            "listChanged": true
                        }
                    },
                    "serverInfo": {
                        "name": "aanya-desktop",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                })),
                error: None,
            },

            "ping" => JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: Some(json!({})),
                error: None,
            },

            "tools/list" => JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: Some(json!({
                    "tools": all_tool_definitions()
                })),
                error: None,
            },

            "tools/call" => {
                let params = params.unwrap_or(json!({}));
                let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));

                let call_result = dispatch_tool_call_with_state(
                    &*self.backend,
                    &self.apps_toml_path,
                    &self.safety,
                    tool_name,
                    args,
                );
                JsonRpcResponse {
                    jsonrpc: "2.0".into(),
                    id,
                    result: Some(serde_json::to_value(call_result).unwrap_or(json!({}))),
                    error: None,
                }
            }

            unknown => JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id,
                result: None,
                error: Some(JsonRpcError {
                    code: -32601,
                    message: format!("Method not found: '{unknown}'"),
                    data: None,
                }),
            },
        }
    }
}
