//! Bridges configured stdio MCP servers (such as ANARC) into `aanya-tools::ToolRegistry`.

use aanya_browser::{
    MAX_BROWSER_OUTPUT_CHARS, annotate_browser_error, bound_browser_output, resolve_anarc_command,
    wrap_untrusted_web_output,
};
use aanya_config::AanyaConfig;
use aanya_mcp::{McpStdioClient, sanitize_tool_alias};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use aanya_types::{TaintLevel, Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

struct McpProxyTool {
    spec: ToolSpec,
    server_name: String,
    remote_name: String,
    client: Arc<Mutex<McpStdioClient>>,
}

impl Tool for McpProxyTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        ctx: ToolCtx,
        args: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            if ctx.cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let mut client = tokio::select! {
                biased;
                () = ctx.cancel.cancelled() => return Err(ToolError::Cancelled),
                guard = self.client.lock() => guard,
            };
            let timeout_dur = Duration::from_millis(self.spec.timeout_ms.max(100));
            let call_res = tokio::time::timeout(
                timeout_dur,
                client.call_tool_cancellable(&self.remote_name, args, ctx.cancel.clone()),
            )
            .await;

            let resp = match call_res {
                Ok(Ok(r)) => r,
                Ok(Err(aanya_mcp::McpError::Cancelled)) => {
                    return Err(ToolError::Cancelled);
                }
                Ok(Err(e)) => {
                    let msg = if self.server_name == "browser" {
                        annotate_browser_error(&self.spec.alias, &e.to_string())
                    } else {
                        e.to_string()
                    };
                    return Ok(ToolOutput {
                        content: msg,
                        is_error: true,
                        taint: TaintLevel::LocalOnly,
                    });
                }
                Err(_) => {
                    let msg = if self.server_name == "browser" {
                        annotate_browser_error(&self.spec.alias, "request timed out")
                    } else {
                        "MCP tool call timed out".to_owned()
                    };
                    return Ok(ToolOutput {
                        content: msg,
                        is_error: true,
                        taint: TaintLevel::LocalOnly,
                    });
                }
            };

            if let Some(err) = resp.get("error") {
                let err_str = err.to_string();
                let msg = if self.server_name == "browser" {
                    annotate_browser_error(&self.spec.alias, &err_str)
                } else {
                    err_str
                };
                return Ok(ToolOutput {
                    content: msg,
                    is_error: true,
                    taint: TaintLevel::LocalOnly,
                });
            }

            let result = resp.get("result").cloned().unwrap_or(resp);
            let is_error = result
                .get("isError")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);

            let raw_content = if let Some(arr) = result.get("content").and_then(|c| c.as_array()) {
                arr.iter()
                    .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                result.to_string()
            };

            let content = if self.server_name == "browser" {
                if is_error {
                    annotate_browser_error(&self.spec.alias, &raw_content)
                } else {
                    let (bounded, _) = bound_browser_output(&raw_content, MAX_BROWSER_OUTPUT_CHARS);
                    wrap_untrusted_web_output(&bounded)
                }
            } else {
                raw_content
            };

            Ok(ToolOutput {
                content,
                is_error,
                taint: TaintLevel::LocalOnly,
            })
        })
    }
}

pub fn infer_mcp_tier(
    overrides: &std::collections::BTreeMap<String, Tier>,
    server_name: &str,
    tool_name: &str,
) -> Tier {
    let canonical = format!("{server_name}.{tool_name}");
    let alias = sanitize_tool_alias(server_name, tool_name);
    if let Some(&t) = overrides
        .get(&canonical)
        .or_else(|| overrides.get(&alias))
        .or_else(|| overrides.get(tool_name))
    {
        return t;
    }
    // Fail closed to Tier 3 (ShellControl) for any unlisted MCP tool.
    Tier::ShellControl
}

/// Connects to enabled `autoStart` stdio MCP servers and registers their tools.
/// Connection failures are non-fatal so native Rust tools remain available, and
/// existing native tool aliases are never overwritten by legacy MCP servers.
pub async fn attach_mcp_servers(cfg: &AanyaConfig, registry: &mut ToolRegistry) {
    for (server_name, server_cfg) in &cfg.servers.servers {
        if !server_cfg.enabled || !server_cfg.auto_start {
            continue;
        }
        if server_cfg.transport != "stdio" {
            continue;
        }
        let resolved_cmd = if server_name == "browser" {
            resolve_anarc_command(server_cfg.command.as_deref())
        } else {
            server_cfg.command.clone()
        };
        let Some(cmd) = resolved_cmd else {
            continue;
        };
        let args: Vec<&str> = server_cfg.args.iter().map(String::as_str).collect();
        let Ok(mut client) = McpStdioClient::connect(&cmd, &args).await else {
            continue;
        };
        let Ok(tools) = client.list_tools().await else {
            continue;
        };
        let shared = Arc::new(Mutex::new(client));
        for info in tools {
            let alias = sanitize_tool_alias(server_name, &info.name);
            if registry.get(&alias).is_some() {
                continue;
            }
            let tier = infer_mcp_tier(&cfg.policy.tool_tier_overrides, server_name, &info.name);
            let spec = ToolSpec {
                name: format!("{server_name}.{}", info.name),
                alias,
                description: info.description,
                short_description: None,
                input_schema: info.input_schema,
                annotations: ToolAnnotations {
                    read_only_hint: Some(tier == Tier::ReadOnly),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(tier == Tier::ReadOnly),
                    open_world_hint: Some(true),
                },
                category: server_name.clone(),
                tool_group: None,
                tainted_output: Some(true),
                tier,
                timeout_ms: 30_000,
            };
            registry.register(Arc::new(McpProxyTool {
                spec,
                server_name: server_name.clone(),
                remote_name: info.name,
                client: Arc::clone(&shared),
            }));
        }
    }
}
