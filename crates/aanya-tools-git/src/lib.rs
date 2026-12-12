//! Git tools running behind `aanya-sandbox-core` with remote operations blocked per D5 (`R-P4-04`).

use aanya_sandbox_core::{SandboxProfile, WorkspaceRoot, run_sandboxed};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use aanya_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use serde::Deserialize;
use std::sync::Arc;

const BLOCKED_SUBCOMMANDS: [&str; 5] = ["push", "fetch", "pull", "remote", "clone"];

pub struct GitTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct GitArgs {
    subcommand: String,
    #[serde(default)]
    args: Vec<String>,
}

impl GitTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: ToolSpec {
                name: "git.exec".to_owned(),
                alias: "git_exec".to_owned(),
                description:
                    "Run local git operations (status/diff/log/commit); remote ops blocked"
                        .to_owned(),
                short_description: None,
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "subcommand": { "type": "string" },
                        "args": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["subcommand"]
                }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(false),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(false),
                    open_world_hint: Some(false),
                },
                category: "git".to_owned(),
                tool_group: None,
                tainted_output: None,
                tier: Tier::WorkspaceWrite,
                timeout_ms: 15_000,
            },
        }
    }
}

impl Tool for GitTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: GitArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sub = args.subcommand.trim().to_lowercase();
            if BLOCKED_SUBCOMMANDS.contains(&sub.as_str()) {
                return Err(ToolError::PermissionDenied(format!(
                    "Remote git operation '{sub}' is disabled (D5)"
                )));
            }
            let mut cmd_parts: Vec<&str> = Vec::with_capacity(args.args.len() + 1);
            cmd_parts.push(args.subcommand.as_str());
            for a in &args.args {
                cmd_parts.push(a.as_str());
            }
            let out = run_sandboxed(
                "git",
                &cmd_parts,
                self.root.root_path(),
                &SandboxProfile::default(),
            )
            .await
            .map_err(|e| ToolError::Execution(e.to_string()))?;
            let body = if out.stdout.is_empty() {
                out.stderr
            } else {
                out.stdout
            };
            Ok(ToolOutput {
                content: format!("exit={}\n{body}", out.exit_code),
                is_error: out.exit_code != 0,
                ..Default::default()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    #[tokio::test]
    async fn blocks_remote_git_ops_and_allows_version() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let Ok(ws) = WorkspaceRoot::open(tmp.path()) else {
            return;
        };
        let tool = GitTool::new(Arc::new(ws));
        let blocked = tool
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "subcommand": "push" }),
            )
            .await;
        assert!(matches!(blocked, Err(ToolError::PermissionDenied(_))));

        let ok = tool
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "subcommand": "--version" }),
            )
            .await;
        assert!(matches!(ok, Ok(ref o) if !o.is_error && o.content.contains("git version")));
    }
}
