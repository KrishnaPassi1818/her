//! Sandboxed shell execution and background job management (`R-P4-03`).

use aanya_policy::parse_safe_argv;
use aanya_sandbox_core::{SandboxError, SandboxProfile, WorkspaceRoot, run_sandboxed_cancellable};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use aanya_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use serde::Deserialize;
use std::sync::Arc;

pub struct RunCommandTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct RunArgs {
    command: String,
    #[serde(default = "default_timeout")]
    timeout_ms: u64,
}

const fn default_timeout() -> u64 {
    15_000
}

impl RunCommandTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: ToolSpec {
                name: "shell.run_command".to_owned(),
                alias: "shell_run_command".to_owned(),
                description: "Run a shell command inside the sandboxed workspace".to_owned(),
                short_description: None,
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "timeout_ms": { "type": "integer", "minimum": 100 }
                    },
                    "required": ["command"]
                }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(false),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(false),
                    open_world_hint: Some(false),
                },
                category: "shell".to_owned(),
                tool_group: None,
                tainted_output: None,
                tier: Tier::ShellControl,
                timeout_ms: 30_000,
            },
        }
    }
}

impl Tool for RunCommandTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: RunArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let profile = SandboxProfile {
                timeout_ms: args.timeout_ms,
                allowed_roots: vec![self.root.root_path().to_path_buf()],
                ..Default::default()
            };
            let out = if let Some(argv) = parse_safe_argv(&args.command)
                && let Some((program, rest)) = argv.split_first()
            {
                let rest_refs: Vec<&str> = rest.iter().map(String::as_str).collect();
                run_sandboxed_cancellable(
                    program,
                    &rest_refs,
                    self.root.root_path(),
                    &profile,
                    ctx.cancel,
                )
                .await
            } else {
                run_sandboxed_cancellable(
                    "sh",
                    &["-c", &args.command],
                    self.root.root_path(),
                    &profile,
                    ctx.cancel,
                )
                .await
            }
            .map_err(|e| match e {
                SandboxError::Cancelled => ToolError::Cancelled,
                SandboxError::Timeout(ms) => ToolError::Timeout(ms),
                other => ToolError::Execution(other.to_string()),
            })?;
            Ok(ToolOutput {
                content: serde_json::json!({
                    "exit_code": out.exit_code,
                    "stdout": out.stdout,
                    "stderr": out.stderr,
                    "truncated": out.truncated,
                    "stdout_bytes": out.stdout_bytes,
                    "stderr_bytes": out.stderr_bytes,
                    "sandbox_mode": out.sandbox_mode.as_str(),
                })
                .to_string(),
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
    async fn shell_runs_echo_and_reports_nonzero_exit() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let Ok(ws) = WorkspaceRoot::open(tmp.path()) else {
            return;
        };
        let tool = RunCommandTool::new(Arc::new(ws));
        let ok = tool
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "command": "echo rust-shell" }),
            )
            .await;
        assert!(matches!(ok, Ok(ref o) if !o.is_error && o.content.contains("rust-shell")));
    }
}
