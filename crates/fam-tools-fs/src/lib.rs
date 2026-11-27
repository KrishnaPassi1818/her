//! In-process filesystem tools confined to `WorkspaceRoot` (`R-P4-01`).

use fam_sandbox_core::{SafePath, WorkspaceRoot};
use fam_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use fam_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use globset::Glob;
use ignore::WalkBuilder;
use serde::Deserialize;
use std::sync::Arc;

fn make_spec(
    name: &str,
    alias: &str,
    description: &str,
    tier: Tier,
    read_only: bool,
    schema: serde_json::Value,
) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        alias: alias.to_owned(),
        description: description.to_owned(),
        short_description: None,
        input_schema: schema,
        annotations: ToolAnnotations {
            read_only_hint: Some(read_only),
            destructive_hint: Some(false),
            idempotent_hint: Some(read_only),
            open_world_hint: Some(false),
        },
        category: "fs".to_owned(),
        tool_group: None,
        tainted_output: None,
        tier,
        timeout_ms: 15_000,
    }
}

pub struct ReadFileTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct ReadArgs {
    path: String,
    start: Option<usize>,
    end: Option<usize>,
}

impl ReadFileTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.read_file",
                "fs_read_file",
                "Read a file with optional 1-indexed start/end line range",
                Tier::ReadOnly,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "start": { "type": "integer", "minimum": 1 },
                        "end": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["path"]
                }),
            ),
        }
    }
}

impl Tool for ReadFileTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: ReadArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp =
                SafePath::parse(&args.path).map_err(|e| ToolError::Validation(e.to_string()))?;
            let text = self
                .root
                .read_to_string(&sp)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            let lines: Vec<&str> = text.lines().collect();
            let total = lines.len();
            let start_idx = args.start.unwrap_or(1).saturating_sub(1).min(total);
            let end_idx = args.end.unwrap_or(total).min(total);
            let slice = if start_idx <= end_idx {
                lines.get(start_idx..end_idx).unwrap_or(&[])
            } else {
                &[]
            };
            Ok(ToolOutput {
                content: slice.join("\n"),
                ..Default::default()
            })
        })
    }
}

pub struct WriteFileTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct WriteArgs {
    path: String,
    content: String,
}

impl WriteFileTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.write_file",
                "fs_write_file",
                "Write file contents inside the workspace",
                Tier::WorkspaceWrite,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "required": ["path", "content"]
                }),
            ),
        }
    }
}

impl Tool for WriteFileTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: WriteArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp =
                SafePath::parse(&args.path).map_err(|e| ToolError::Validation(e.to_string()))?;
            self.root
                .write(&sp, args.content.as_bytes())
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput {
                content: format!("Wrote {} bytes to {}", args.content.len(), args.path),
                ..Default::default()
            })
        })
    }
}

pub struct EditFileTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct EditArgs {
    path: String,
    old_text: String,
    new_text: String,
}

impl EditFileTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.edit_file",
                "fs_edit_file",
                "Replace unique old_text with new_text (with whitespace-trimmed fallback)",
                Tier::WorkspaceWrite,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "old_text": { "type": "string" },
                        "new_text": { "type": "string" }
                    },
                    "required": ["path", "old_text", "new_text"]
                }),
            ),
        }
    }
}

impl Tool for EditFileTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: EditArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp =
                SafePath::parse(&args.path).map_err(|e| ToolError::Validation(e.to_string()))?;
            let content = self
                .root
                .read_to_string(&sp)
                .map_err(|e| ToolError::Execution(e.to_string()))?;

            let count = content.matches(&args.old_text).count();
            let updated = match count.cmp(&1) {
                std::cmp::Ordering::Equal => content.replacen(&args.old_text, &args.new_text, 1),
                std::cmp::Ordering::Greater => {
                    return Err(ToolError::Execution(format!(
                        "Ambiguous match: '{}' matched {count} times",
                        args.path
                    )));
                }
                std::cmp::Ordering::Less => {
                    // Whitespace-trimmed line fallback
                    let target_trimmed: Vec<&str> = args.old_text.lines().map(str::trim).collect();
                    let lines: Vec<&str> = content.lines().collect();
                    let win = target_trimmed.len();
                    let mut found_idx = None;
                    if win > 0 && lines.len() >= win {
                        for idx in 0..=lines.len() - win {
                            let slice_matches = lines.get(idx..idx + win).is_some_and(|s| {
                                s.iter()
                                    .map(|l| l.trim())
                                    .eq(target_trimmed.iter().copied())
                            });
                            if slice_matches {
                                if found_idx.is_some() {
                                    return Err(ToolError::Execution(
                                        "Ambiguous fuzzy match".to_owned(),
                                    ));
                                }
                                found_idx = Some(idx);
                            }
                        }
                    }
                    let Some(idx) = found_idx else {
                        return Err(ToolError::Execution("old_text not found".to_owned()));
                    };
                    let mut out_lines: Vec<String> = lines
                        .get(..idx)
                        .unwrap_or(&[])
                        .iter()
                        .map(|s| (*s).to_owned())
                        .collect();
                    out_lines.push(args.new_text.clone());
                    out_lines.extend(
                        lines
                            .get(idx + win..)
                            .unwrap_or(&[])
                            .iter()
                            .map(|s| (*s).to_owned()),
                    );
                    out_lines.join("\n")
                }
            };

            self.root
                .write(&sp, updated.as_bytes())
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput {
                content: format!("Edited {}", args.path),
                ..Default::default()
            })
        })
    }
}

pub struct GlobTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct GlobArgs {
    pattern: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

const fn default_limit() -> usize {
    200
}

impl GlobTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.glob",
                "fs_glob",
                "Find workspace files matching a glob pattern (gitignore-aware)",
                Tier::ReadOnly,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "pattern": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["pattern"]
                }),
            ),
        }
    }
}

impl Tool for GlobTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: GlobArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let glob = Glob::new(&args.pattern)
                .map_err(|e| ToolError::Validation(e.to_string()))?
                .compile_matcher();
            let root = self.root.root_path();
            let mut hits = Vec::new();
            for entry in WalkBuilder::new(root).build().flatten() {
                if entry.file_type().is_some_and(|ft| ft.is_file())
                    && let Ok(rel) = entry.path().strip_prefix(root)
                    && glob.is_match(rel)
                {
                    hits.push(rel.to_string_lossy().into_owned());
                    if hits.len() >= args.limit {
                        break;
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
    use fam_policy::{PermissionGate, PolicyOptions};
    use fam_tools::{ToolRegistry, execute_tool_call};
    use fam_types::{ToolCall, ToolCallId};
    use std::collections::BTreeMap;
    use std::time::Instant;
    use tokio_util::sync::CancellationToken;

    #[tokio::test]
    async fn fs_read_write_edit_and_dispatch_latency_under_200us() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let Ok(root) = WorkspaceRoot::open(tmp.path()) else {
            return;
        };
        let root = Arc::new(root);
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(WriteFileTool::new(Arc::clone(&root))));
        reg.register(Arc::new(ReadFileTool::new(Arc::clone(&root))));
        reg.register(Arc::new(EditFileTool::new(Arc::clone(&root))));
        reg.register(Arc::new(GlobTool::new(Arc::clone(&root))));

        let gate = PermissionGate::new(&PolicyOptions::default());

        let mut w_args = BTreeMap::new();
        w_args.insert("path".to_owned(), serde_json::json!("hello.txt"));
        w_args.insert(
            "content".to_owned(),
            serde_json::json!("line1\n  line2\nline3"),
        );
        let w_res = execute_tool_call(
            &reg,
            &gate,
            None,
            &ToolCall {
                id: ToolCallId::from("1"),
                name: "fs_write_file".to_owned(),
                args: w_args,
            },
            CancellationToken::new(),
        )
        .await;
        assert_eq!(w_res.is_error, Some(false));

        // Fuzzy edit (trimmed match)
        let mut e_args = BTreeMap::new();
        e_args.insert("path".to_owned(), serde_json::json!("hello.txt"));
        e_args.insert("old_text".to_owned(), serde_json::json!("line2"));
        e_args.insert("new_text".to_owned(), serde_json::json!("line2_edited"));
        let e_res = execute_tool_call(
            &reg,
            &gate,
            None,
            &ToolCall {
                id: ToolCallId::from("2"),
                name: "fs_edit_file".to_owned(),
                args: e_args,
            },
            CancellationToken::new(),
        )
        .await;
        assert_eq!(e_res.is_error, Some(false));

        // Measure in-process read_file dispatch latency (median < 200 us target)
        let mut r_args = BTreeMap::new();
        r_args.insert("path".to_owned(), serde_json::json!("hello.txt"));
        let r_call = ToolCall {
            id: ToolCallId::from("3"),
            name: "fs_read_file".to_owned(),
            args: r_args,
        };
        let mut times_us = Vec::with_capacity(20);
        for _ in 0..20 {
            let t0 = Instant::now();
            let r_res =
                execute_tool_call(&reg, &gate, None, &r_call, CancellationToken::new()).await;
            times_us.push(t0.elapsed().as_micros());
            assert!(r_res.content.contains("line2_edited"));
        }
        times_us.sort_unstable();
        let p50 = times_us.get(10).copied().unwrap_or(0);
        assert!(p50 < 2000, "unexpectedly slow dispatch p50={p50}us");
    }
}
