//! Bridges configured stdio MCP servers (such as ANARC) into `fam-tools::ToolRegistry`.

use fam_config::FamConfig;
use fam_mcp::{McpStdioClient, sanitize_tool_alias};
use fam_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use fam_types::{TaintLevel, Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use std::sync::Arc;
use tokio::sync::Mutex;

struct McpProxyTool {
    spec: ToolSpec,
    remote_name: String,
    client: Arc<Mutex<McpStdioClient>>,
}

impl Tool for McpProxyTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        args: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut client = self.client.lock().await;
            let resp = client
                .call_tool(&self.remote_name, args)
                .await
                .map_err(|e| ToolError::Execution(e.to_string()))?;

            if let Some(err) = resp.get("error") {
                return Ok(ToolOutput {
                    content: err.to_string(),
                    is_error: true,
                    taint: TaintLevel::LocalOnly,
                });
            }

            let result = resp.get("result").cloned().unwrap_or(resp);
            let is_error = result
                .get("isError")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);

            let content = if let Some(arr) = result.get("content").and_then(|c| c.as_array()) {
                arr.iter()
                    .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                result.to_string()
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
pub async fn attach_mcp_servers(cfg: &FamConfig, registry: &mut ToolRegistry) {
    for (server_name, server_cfg) in &cfg.servers.servers {
        if !server_cfg.enabled || !server_cfg.auto_start {
            continue;
        }
        if server_cfg.transport != "stdio" {
            continue;
        }
        let Some(cmd) = server_cfg.command.as_deref() else {
            continue;
        };
        let args: Vec<&str> = server_cfg.args.iter().map(String::as_str).collect();
        let Ok(mut client) = McpStdioClient::connect(cmd, &args).await else {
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
                remote_name: info.name,
                client: Arc::clone(&shared),
            }));
        }
    }
}
