//! Structured test/lint/build runners and failure digest extraction (`R-P4-05`).

use aanya_sandbox_core::{SandboxProfile, WorkspaceRoot, run_sandboxed};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use aanya_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestDigest {
    pub exit_code: i32,
    pub passed: bool,
    pub failing_lines: Vec<String>,
}

/// Extracts a concise failure digest from raw `cargo`/`vitest`/`pytest`/`go` test output.
pub fn parse_test_digest(raw: &str, exit_code: i32) -> TestDigest {
    let mut failing_lines: Vec<String> = raw
        .lines()
        .filter(|l| {
            let low = l.to_lowercase();
            low.contains("fail")
                || low.contains("error")
                || low.contains("panicked at")
                || low.contains("left:")
                || low.contains("right:")
                || low.contains("assertion")
                || low.contains("expected")
                || (exit_code != 0
                    && (low.contains("warning:")
                        || low.contains("unused return value")
                        || l.contains(" --> ")))
        })
        .take(30)
        .map(str::to_owned)
        .collect();
    if exit_code != 0 && failing_lines.is_empty() {
        failing_lines = raw.lines().rev().take(20).map(str::to_owned).collect();
        failing_lines.reverse();
    }
    TestDigest {
        exit_code,
        passed: exit_code == 0,
        failing_lines,
    }
}

pub struct TestRunTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct TestArgs {
    runner: String,
    #[serde(default)]
    args: Vec<String>,
}

impl TestRunTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: ToolSpec {
                name: "code.test_run".to_owned(),
                alias: "code_test_run".to_owned(),
                description:
                    "Run project tests (cargo/pnpm/pytest/go) with structured failure digest"
                        .to_owned(),
                short_description: None,
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "runner": { "type": "string", "enum": ["cargo", "pnpm", "pytest", "go"] },
                        "args": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["runner"]
                }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(true),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(true),
                    open_world_hint: Some(false),
                },
                category: "code".to_owned(),
                tool_group: None,
                tainted_output: None,
                tier: Tier::ReadOnly,
                timeout_ms: 60_000,
            },
        }
    }
}

impl Tool for TestRunTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: TestArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mut cmd_parts: Vec<&str> = vec!["test"];
            for (idx, a) in args.args.iter().enumerate() {
                if idx == 0 && a == "test" {
                    continue;
                }
                cmd_parts.push(a.as_str());
            }
            let out = run_sandboxed(
                &args.runner,
                &cmd_parts,
                self.root.root_path(),
                &SandboxProfile {
                    timeout_ms: 60_000,
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| ToolError::Execution(e.to_string()))?;
            let combined = format!("{}\n{}", out.stdout, out.stderr);
            let digest = parse_test_digest(&combined, out.exit_code);
            let content =
                serde_json::to_string(&digest).map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput {
                content,
                is_error: !digest.passed,
                ..Default::default()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_failure_digest_lines() {
        let d = parse_test_digest(
            "test a ... ok\nFAIL src/math.test.ts:12\nError: expected 4",
            1,
        );
        assert!(!d.passed);
        assert_eq!(d.failing_lines.len(), 2);
    }

    #[test]
    fn retains_compiler_warnings_on_failed_test_run() {
        let d = parse_test_digest(
            "warning: unused return value of `str::replace` that must be used\n --> src/slug.rs:5:5\nerror: test failed",
            101,
        );
        assert!(!d.passed);
        assert!(
            d.failing_lines
                .iter()
                .any(|l| l.contains("unused return value"))
        );
        assert!(
            d.failing_lines
                .iter()
                .any(|l| l.contains("src/slug.rs:5:5"))
        );
    }
}
