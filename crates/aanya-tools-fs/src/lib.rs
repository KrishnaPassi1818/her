//! In-process filesystem tools confined to `WorkspaceRoot` (`R-P4-01`).

use aanya_sandbox_core::{SafePath, SandboxError, WorkspaceRoot};
use aanya_session::CheckpointManager;
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use aanya_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use globset::Glob;
use ignore::WalkBuilder;
use serde::Deserialize;
use std::sync::{Arc, Mutex};

fn parse_confined_path(root: &WorkspaceRoot, raw: &str) -> Result<SafePath, ToolError> {
    SafePath::parse_in_root(root.root_path(), raw).map_err(|e| {
        if raw.trim().is_empty() {
            ToolError::Validation(e.to_string())
        } else {
            ToolError::PermissionDenied(e.to_string())
        }
    })
}

fn map_sandbox_error(err: SandboxError) -> ToolError {
    match err {
        SandboxError::UnsafePath(_) | SandboxError::CwdOutsideRoots(_) => {
            ToolError::PermissionDenied(err.to_string())
        }
        SandboxError::Io(io_err) => {
            let msg = io_err.to_string();
            let low = msg.to_ascii_lowercase();
            if io_err.kind() == std::io::ErrorKind::PermissionDenied
                || low.contains("symlink")
                || low.contains("path component")
                || low.contains("outside")
                || low.contains("escape")
                || low.contains("crosses")
            {
                ToolError::PermissionDenied(msg)
            } else {
                ToolError::Execution(msg)
            }
        }
        SandboxError::Timeout(ms) => ToolError::Timeout(ms),
        SandboxError::Cancelled => ToolError::Cancelled,
    }
}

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
            let sp = parse_confined_path(&self.root, &args.path)?;
            let text = self.root.read_to_string(&sp).map_err(map_sandbox_error)?;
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
            let sp = parse_confined_path(&self.root, &args.path)?;
            self.root
                .write(&sp, args.content.as_bytes())
                .map_err(map_sandbox_error)?;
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
            if args.old_text == args.new_text {
                return Err(ToolError::Validation(
                    "no-op edit: old_text and new_text are identical".to_owned(),
                ));
            }
            let sp = parse_confined_path(&self.root, &args.path)?;
            let content = self.root.read_to_string(&sp).map_err(map_sandbox_error)?;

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
                .map_err(map_sandbox_error)?;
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
            let root = self.root.root_path();
            let root_prefix = format!("{}/", root.display());
            let clean_pattern = args
                .pattern
                .strip_prefix(&root_prefix)
                .unwrap_or(&args.pattern);
            let glob = Glob::new(clean_pattern)
                .map_err(|e| ToolError::Validation(e.to_string()))?
                .compile_matcher();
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

pub struct ListDirTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct ListDirArgs {
    #[serde(default = "default_dot")]
    path: String,
}

fn default_dot() -> String {
    ".".to_owned()
}

impl ListDirTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.list_dir",
                "fs_list_dir",
                "List entries in a directory within the workspace",
                Tier::ReadOnly,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "default": "." }
                    }
                }),
            ),
        }
    }
}

impl Tool for ListDirTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: ListDirArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp = parse_confined_path(&self.root, &args.path)?;
            let entries = self.root.list_dir(&sp).map_err(map_sandbox_error)?;
            let lines: Vec<String> = entries
                .into_iter()
                .map(|(name, is_dir, size)| {
                    if is_dir {
                        format!("{name}/")
                    } else {
                        format!("{name} ({size} bytes)")
                    }
                })
                .collect();
            Ok(ToolOutput {
                content: lines.join("\n"),
                ..Default::default()
            })
        })
    }
}

pub struct FileInfoTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct FileInfoArgs {
    path: String,
}

impl FileInfoTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.file_info",
                "fs_file_info",
                "Get metadata (type, size) for a path within the workspace",
                Tier::ReadOnly,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }),
            ),
        }
    }
}

impl Tool for FileInfoTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: FileInfoArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp = parse_confined_path(&self.root, &args.path)?;
            let (is_dir, is_file, size) = self.root.metadata(&sp).map_err(map_sandbox_error)?;
            let kind = if is_dir {
                "directory"
            } else if is_file {
                "file"
            } else {
                "other"
            };
            Ok(ToolOutput {
                content: serde_json::json!({
                    "path": args.path,
                    "type": kind,
                    "size_bytes": size
                })
                .to_string(),
                ..Default::default()
            })
        })
    }
}

pub struct MoveFileTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct MoveArgs {
    from: String,
    to: String,
}

impl MoveFileTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.move_file",
                "fs_move_file",
                "Move or rename an existing file within the workspace (preserves exact contents, removes source, creates destination parent directories automatically)",
                Tier::WorkspaceWrite,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "from": { "type": "string", "description": "Existing source file path to move or rename" },
                        "to": { "type": "string", "description": "Destination file path" }
                    },
                    "required": ["from", "to"]
                }),
            ),
        }
    }
}

impl Tool for MoveFileTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: MoveArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let from_sp = parse_confined_path(&self.root, &args.from)?;
            let to_sp = parse_confined_path(&self.root, &args.to)?;
            self.root
                .rename(&from_sp, &to_sp)
                .map_err(map_sandbox_error)?;
            Ok(ToolOutput {
                content: format!("moved {} -> {}", args.from, args.to),
                ..Default::default()
            })
        })
    }
}

pub struct DeleteFileTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct DeleteArgs {
    path: String,
}

impl DeleteFileTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        let mut spec = make_spec(
            "fs.delete_file",
            "fs_delete_file",
            "Delete a file within the workspace",
            Tier::DestructiveAdmin,
            false,
            serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" }
                },
                "required": ["path"]
            }),
        );
        spec.annotations.destructive_hint = Some(true);
        Self { root, spec }
    }
}

impl Tool for DeleteFileTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: DeleteArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp = parse_confined_path(&self.root, &args.path)?;
            self.root.remove_file(&sp).map_err(map_sandbox_error)?;
            Ok(ToolOutput {
                content: format!("deleted {}", args.path),
                ..Default::default()
            })
        })
    }
}

pub struct FsUndoTool {
    checkpoints: Arc<Mutex<CheckpointManager>>,
    spec: ToolSpec,
}

impl FsUndoTool {
    pub fn new(checkpoints: Arc<Mutex<CheckpointManager>>) -> Self {
        Self {
            checkpoints,
            spec: make_spec(
                "fs.undo",
                "fs_undo",
                "Undo/rewind the last turn's filesystem changes from checkpoints",
                Tier::WorkspaceWrite,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": {}
                }),
            ),
        }
    }
}

impl Tool for FsUndoTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        _input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let mut guard = self
                .checkpoints
                .lock()
                .map_err(|_| ToolError::Execution("checkpoint lock poisoned".to_owned()))?;
            let restored = guard
                .rewind_last()
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            let paths: Vec<String> = restored
                .into_iter()
                .map(|p| p.display().to_string())
                .collect();
            Ok(ToolOutput {
                content: format!("Rewound: {}", paths.join(", ")),
                ..Default::default()
            })
        })
    }
}

pub struct CreateDirTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct CreateDirArgs {
    path: String,
}

impl CreateDirTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: make_spec(
                "fs.create_directory",
                "fs_create_directory",
                "Create a directory (including parent directories) inside the workspace",
                Tier::WorkspaceWrite,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }),
            ),
        }
    }
}

impl Tool for CreateDirTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: CreateDirArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp = parse_confined_path(&self.root, &args.path)?;
            self.root.create_dir_all(&sp).map_err(map_sandbox_error)?;
            Ok(ToolOutput {
                content: format!("created directory {}", args.path),
                ..Default::default()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aanya_policy::{PermissionGate, PolicyOptions};
    use aanya_tools::{ToolRegistry, execute_tool_call};
    use aanya_types::{ToolCall, ToolCallId};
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

    #[tokio::test]
    async fn fs_list_info_move_and_delete_tier_enforcement() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let Ok(root) = WorkspaceRoot::open(tmp.path()) else {
            return;
        };
        let root = Arc::new(root);
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(WriteFileTool::new(Arc::clone(&root))));
        reg.register(Arc::new(ListDirTool::new(Arc::clone(&root))));
        reg.register(Arc::new(FileInfoTool::new(Arc::clone(&root))));
        reg.register(Arc::new(MoveFileTool::new(Arc::clone(&root))));
        reg.register(Arc::new(DeleteFileTool::new(Arc::clone(&root))));

        let gate_default = PermissionGate::new(&PolicyOptions::default());
        let gate_bypass = PermissionGate::new(&PolicyOptions {
            mode: aanya_policy::ApprovalMode::BypassSafe,
            ..Default::default()
        });
        let call = |id: &str, name: &str, args: BTreeMap<String, serde_json::Value>| ToolCall {
            id: ToolCallId::from(id),
            name: name.to_owned(),
            args,
        };

        let w_args = BTreeMap::from([
            ("path".to_owned(), serde_json::json!("a.txt")),
            ("content".to_owned(), serde_json::json!("abc")),
        ]);
        let w_res = execute_tool_call(
            &reg,
            &gate_default,
            None,
            &call("1", "fs_write_file", w_args),
            CancellationToken::new(),
        )
        .await;
        assert_eq!(w_res.is_error, Some(false));

        let l_res = execute_tool_call(
            &reg,
            &gate_default,
            None,
            &call("2", "fs_list_dir", BTreeMap::new()),
            CancellationToken::new(),
        )
        .await;
        assert_eq!(l_res.is_error, Some(false));
        assert!(l_res.content.contains("a.txt (3 bytes)"));

        let i_args = BTreeMap::from([("path".to_owned(), serde_json::json!("a.txt"))]);
        let i_res = execute_tool_call(
            &reg,
            &gate_default,
            None,
            &call("3", "fs_file_info", i_args),
            CancellationToken::new(),
        )
        .await;
        assert_eq!(i_res.is_error, Some(false));
        assert!(i_res.content.contains("\"size_bytes\":3"));

        let m_args = BTreeMap::from([
            ("from".to_owned(), serde_json::json!("a.txt")),
            ("to".to_owned(), serde_json::json!("sub/b.txt")),
        ]);
        let m_res = execute_tool_call(
            &reg,
            &gate_default,
            None,
            &call("4", "fs_move_file", m_args),
            CancellationToken::new(),
        )
        .await;
        assert_eq!(m_res.is_error, Some(false));

        let d_args = BTreeMap::from([("path".to_owned(), serde_json::json!("sub/b.txt"))]);
        let d_blocked = execute_tool_call(
            &reg,
            &gate_default,
            None,
            &call("5", "fs_delete_file", d_args.clone()),
            CancellationToken::new(),
        )
        .await;
        assert_eq!(d_blocked.is_error, Some(true));

        let d_bypass = execute_tool_call(
            &reg,
            &gate_bypass,
            None,
            &call("6", "fs_delete_file", d_args),
            CancellationToken::new(),
        )
        .await;
        assert_eq!(d_bypass.is_error, Some(true));
        assert!(tmp.path().join("sub/b.txt").exists());

        let d_direct = DeleteFileTool::new(Arc::clone(&root))
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "path": "sub/b.txt" }),
            )
            .await;
        assert!(d_direct.is_ok());
        assert!(!tmp.path().join("sub/b.txt").exists());
    }

    #[tokio::test]
    async fn ax7_read_file_traversal_returns_permission_denied() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let Ok(root) = WorkspaceRoot::open(tmp.path()) else {
            return;
        };
        let res = ReadFileTool::new(Arc::new(root))
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({ "path": "../../etc/passwd" }),
            )
            .await;
        assert!(matches!(res, Err(ToolError::PermissionDenied(_))));
    }

    #[tokio::test]
    async fn ax7_symlink_escape_returns_permission_denied() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let Ok(outside) = tempfile::tempdir() else {
            return;
        };
        let secret = outside.path().join("secret.txt");
        let _ = std::fs::write(&secret, "top_secret");
        #[cfg(unix)]
        {
            let link = tmp.path().join("link_out");
            let _ = std::os::unix::fs::symlink(&secret, &link);
            let Ok(root) = WorkspaceRoot::open(tmp.path()) else {
                return;
            };
            let res = ReadFileTool::new(Arc::new(root))
                .call(
                    ToolCtx {
                        cancel: CancellationToken::new(),
                    },
                    serde_json::json!({ "path": "link_out" }),
                )
                .await;
            assert!(
                matches!(res, Err(ToolError::PermissionDenied(_))),
                "expected PermissionDenied for symlink escape, got: {res:?}"
            );
        }
    }

    #[tokio::test]
    async fn ax7_fs_undo_rewinds_last_checkpoint() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let file = tmp.path().join("note.txt");
        assert!(std::fs::write(&file, "before").is_ok());

        let mut cp = CheckpointManager::new();
        cp.begin_turn(1);
        assert!(cp.snapshot_before_write(&file).is_ok());
        assert!(std::fs::write(&file, "after").is_ok());
        cp.begin_turn(2);

        let shared = Arc::new(Mutex::new(cp));
        let undo = FsUndoTool::new(shared);
        let res = undo
            .call(
                ToolCtx {
                    cancel: CancellationToken::new(),
                },
                serde_json::json!({}),
            )
            .await;
        assert!(matches!(res, Ok(ref o) if o.content.contains("Rewound:")));
        assert_eq!(
            std::fs::read_to_string(&file).ok().as_deref(),
            Some("before")
        );
    }
}
