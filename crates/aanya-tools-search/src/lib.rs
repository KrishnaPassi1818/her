//! In-process gitignore-aware grep and symbol search (`R-P4-02`).

use aanya_sandbox_core::WorkspaceRoot;
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use aanya_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use ignore::WalkBuilder;
use regex::Regex;
use serde::Deserialize;
use std::sync::Arc;

pub struct GrepTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct GrepArgs {
    pattern: String,
    #[serde(default = "default_max")]
    max_matches: usize,
}

const fn default_max() -> usize {
    100
}

impl GrepTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: ToolSpec {
                name: "search.grep".to_owned(),
                alias: "search_grep".to_owned(),
                description: "Regex search across workspace files (gitignore-aware)".to_owned(),
                short_description: None,
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string" },
                        "max_matches": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["pattern"]
                }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(true),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(true),
                    open_world_hint: Some(false),
                },
                category: "search".to_owned(),
                tool_group: None,
                tainted_output: None,
                tier: Tier::ReadOnly,
                timeout_ms: 15_000,
            },
        }
    }
}

impl Tool for GrepTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: GrepArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let re = Regex::new(&args.pattern).map_err(|e| ToolError::Validation(e.to_string()))?;
            let root = self.root.root_path();
            let mut hits = Vec::new();
            for entry in WalkBuilder::new(root).build().flatten() {
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let Ok(bytes) = std::fs::read(entry.path()) else {
                    continue;
                };
                if bytes.iter().take(1024).any(|&b| b == 0) {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
                for (idx, line) in text.lines().enumerate() {
                    if re.is_match(line) {
                        hits.push(format!("{}:{}:{line}", rel.display(), idx + 1));
                        if hits.len() >= args.max_matches {
                            return Ok(ToolOutput {
                                content: hits.join("\n"),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            Ok(ToolOutput {
                content: hits.join("\n"),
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
    async fn grep_finds_matches_and_skips_binary() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let _ = std::fs::write(tmp.path().join("a.rs"), "fn main() { /* TODO: x */ }\n");
        let _ = std::fs::write(tmp.path().join("bin.dat"), b"\0\0TODO: hidden");
        let root = Arc::new(
            WorkspaceRoot::open(tmp.path())
                .ok()
                .unwrap_or_else(|| unreachable!()),
        );
        let tool = GrepTool::new(root);
        let res = tool
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "pattern": "TODO" }),
            )
            .await;
        assert!(
            matches!(res, Ok(ref o) if o.content.contains("a.rs:1:") && !o.content.contains("bin.dat"))
        );
    }
}
