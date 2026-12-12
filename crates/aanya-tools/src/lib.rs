//! `Tool` trait, registry, JSON-Schema validation, panic-isolated execution pipeline, and retrieval (`R-P3-01`, `R-P3-02`).

use aanya_context::BlobStore;
use aanya_policy::PermissionGate;
use aanya_provider::repair::{repair_arguments, repair_tool_name};
use aanya_types::{TaintLevel, Tier, ToolCall, ToolResult, ToolSpec};
use futures::future::BoxFuture;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum ToolError {
    #[error("validation error: {0}")]
    Validation(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("execution error: {0}")]
    Execution(String),
    #[error("tool timed out after {0}ms")]
    Timeout(u64),
    #[error("tool cancelled")]
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct ToolCtx {
    pub cancel: CancellationToken,
}

#[derive(Debug, Clone, Default)]
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
    pub taint: TaintLevel,
}

/// Trait implemented by all in-process native tools (`D2`).
pub trait Tool: Send + Sync {
    fn spec(&self) -> &ToolSpec;
    fn call(
        &self,
        ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>>;
}

#[derive(Default)]
pub struct ToolRegistry {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.spec().alias.clone(), tool);
    }

    pub fn get(&self, alias: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(alias).cloned()
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.values().map(|t| t.spec().clone()).collect()
    }

    pub fn aliases(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    /// Retrieves top-K tools by keyword/BM25-style overlap plus always-on `core` tools.
    pub fn retrieve(&self, query: &str, core_aliases: &[&str], k: usize) -> Vec<ToolSpec> {
        const STOP_WORDS: &[&str] = &[
            "a", "an", "and", "at", "by", "for", "from", "in", "into", "is", "it", "of", "on",
            "or", "the", "this", "that", "to", "using", "with",
        ];
        let q_lower = query.to_lowercase();
        let terms: Vec<&str> = q_lower
            .split_whitespace()
            .map(|t| t.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '.'))
            .filter(|t| !t.is_empty() && !STOP_WORDS.contains(t))
            .collect();

        let mut scored: Vec<(usize, ToolSpec)> = Vec::new();
        let mut out: Vec<ToolSpec> = Vec::new();

        for tool in self.tools.values() {
            let spec = tool.spec();
            if core_aliases.contains(&spec.alias.as_str()) {
                out.push(spec.clone());
                continue;
            }
            let alias_lower = spec.alias.to_lowercase();
            let name_lower = spec.name.to_lowercase();
            let hay = format!(
                "{} {} {} {}",
                name_lower,
                alias_lower,
                spec.description.to_lowercase(),
                spec.category.to_lowercase()
            );
            let mut score: usize = 0;
            if (q_lower.contains("http://")
                || q_lower.contains("https://")
                || q_lower.contains("www."))
                && spec.category.eq_ignore_ascii_case("browser")
            {
                score += 15;
            }
            for t in &terms {
                if *t == alias_lower || *t == name_lower {
                    score += 100;
                } else if hay.contains(*t) {
                    score += 1;
                }
            }
            if score > 0 {
                scored.push((score, spec.clone()));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.alias.cmp(&b.1.alias)));
        let remaining = k.saturating_sub(out.len());
        for (_, spec) in scored.into_iter().take(remaining) {
            out.push(spec);
        }
        out
    }
}

fn err_result(call: &ToolCall, name: String, msg: impl Into<String>) -> ToolResult {
    ToolResult {
        call_id: call.id.clone(),
        name,
        content: msg.into(),
        is_error: Some(true),
        taint: None,
        normalized: None,
    }
}

fn evaluate_tool_permission(
    gate: &PermissionGate,
    resolved_name: &str,
    spec: &ToolSpec,
    args_value: &serde_json::Value,
) -> aanya_policy::PermissionDecision {
    let cmd_arg = args_value.get("command").and_then(|v| v.as_str());
    let is_write = spec.tier >= aanya_types::Tier::WorkspaceWrite
        || spec.annotations.read_only_hint == Some(false);
    let mut path_bufs: Vec<std::path::PathBuf> = Vec::new();
    for key in ["path", "source", "destination", "from", "to"] {
        if let Some(p) = args_value.get(key).and_then(|v| v.as_str()) {
            path_bufs.push(std::path::PathBuf::from(p));
        }
    }
    let path_refs: Vec<&std::path::Path> =
        path_bufs.iter().map(std::path::PathBuf::as_path).collect();

    let mut batch_storage: Vec<(String, Option<std::path::PathBuf>)> = Vec::new();
    if let Some(ops) = args_value.get("operations").and_then(|v| v.as_array()) {
        for op in ops {
            if let Some(op_name) = op.get("op").and_then(|v| v.as_str()) {
                let p = op
                    .get("path")
                    .or_else(|| op.get("destination"))
                    .or_else(|| op.get("to"))
                    .and_then(|v| v.as_str())
                    .map(std::path::PathBuf::from);
                batch_storage.push((op_name.to_owned(), p));
            }
        }
    }
    let batch_refs: Vec<(&str, Option<&std::path::Path>)> = batch_storage
        .iter()
        .map(|(op, p)| (op.as_str(), p.as_deref()))
        .collect();

    gate.check_tool_with_context(
        resolved_name,
        Some(&spec.name),
        spec.tier,
        cmd_arg,
        is_write,
        &path_refs,
        &batch_refs,
    )
}

/// Details supplied to an interactive approval handler when policy requires prompting.
#[derive(Debug, Clone)]
pub struct ApprovalRequestInfo {
    pub call_id: String,
    pub tool_name: String,
    pub tier: Tier,
    pub reason: String,
    pub summary: String,
}

/// Decision returned by an interactive approval handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalReply {
    ApproveOnce,
    ApproveSession,
    Deny(Option<String>),
}

/// Single execution pipeline: repair -> validate -> policy -> optional approval -> timeout/panic-isolated run -> blobify.
pub async fn execute_tool_call(
    registry: &ToolRegistry,
    gate: &PermissionGate,
    blob_store: Option<&BlobStore>,
    call: &ToolCall,
    cancel: CancellationToken,
) -> ToolResult {
    execute_tool_call_with_approval(registry, gate, blob_store, call, cancel, |_| async {
        ApprovalReply::Deny(None)
    })
    .await
}

/// Same as [`execute_tool_call`], delegating promptable (`requires_prompt`) policy decisions to `on_prompt`.
pub async fn execute_tool_call_with_approval<F, Fut>(
    registry: &ToolRegistry,
    gate: &PermissionGate,
    blob_store: Option<&BlobStore>,
    call: &ToolCall,
    cancel: CancellationToken,
    on_prompt: F,
) -> ToolResult
where
    F: FnOnce(ApprovalRequestInfo) -> Fut,
    Fut: Future<Output = ApprovalReply>,
{
    let aliases = registry.aliases();
    let Some(resolved_name) = repair_tool_name(&call.name, &aliases) else {
        return err_result(
            call,
            call.name.clone(),
            format!("Unknown tool '{}'", call.name),
        );
    };

    let Some(tool) = registry.get(&resolved_name) else {
        return err_result(call, resolved_name, "Tool missing from registry");
    };

    let spec = tool.spec().clone();
    let repaired_args: BTreeMap<String, serde_json::Value> =
        repair_arguments(&call.args, &spec.input_schema);
    let args_value = serde_json::Value::Object(repaired_args.into_iter().collect());

    if let Err(err) = jsonschema::validate(&spec.input_schema, &args_value) {
        return err_result(call, resolved_name, format!("Validation error: {err}"));
    }

    let decision = evaluate_tool_permission(gate, &resolved_name, &spec, &args_value);
    if !decision.granted {
        if decision.requires_prompt {
            let summary = serde_json::to_string(&args_value).unwrap_or_default();
            match on_prompt(ApprovalRequestInfo {
                call_id: call.id.to_string(),
                tool_name: resolved_name.clone(),
                tier: decision.tier,
                reason: decision.reason.clone(),
                summary,
            })
            .await
            {
                ApprovalReply::ApproveOnce | ApprovalReply::ApproveSession => {}
                ApprovalReply::Deny(custom) => {
                    let msg = custom.unwrap_or(decision.reason);
                    return err_result(
                        call,
                        resolved_name.clone(),
                        format!(
                            "PermissionDenied ({resolved_name} spec_tier={:?}): {msg}",
                            decision.tier
                        ),
                    );
                }
            }
        } else {
            return err_result(
                call,
                resolved_name.clone(),
                format!(
                    "PermissionDenied ({resolved_name} spec_tier={:?}): {}",
                    decision.tier, decision.reason
                ),
            );
        }
    }

    let output = match invoke_tool_with_timeout(tool, args_value, spec.timeout_ms, cancel).await {
        Ok(out) => out,
        Err(msg) => return err_result(call, resolved_name, msg),
    };

    let final_content = if let Some(store) = blob_store
        && store.should_offload(&output.content)
        && let Ok(meta) = store.store(&output.content)
    {
        format!(
            "[Output offloaded to {} ({} lines, {} bytes). Use blob_read/blob_grep.]",
            meta.handle, meta.lines, meta.bytes
        )
    } else {
        output.content
    };

    ToolResult {
        call_id: call.id.clone(),
        name: resolved_name,
        content: final_content,
        is_error: Some(output.is_error),
        taint: Some(output.taint),
        normalized: None,
    }
}

async fn invoke_tool_with_timeout(
    tool: Arc<dyn Tool>,
    args_value: serde_json::Value,
    timeout_ms: u64,
    cancel: CancellationToken,
) -> Result<ToolOutput, String> {
    let ctx = ToolCtx {
        cancel: cancel.clone(),
    };
    let mut handle = tokio::spawn(async move { tool.call(ctx, args_value).await });
    let abort_handle = handle.abort_handle();

    let joined = tokio::select! {
        () = cancel.cancelled() => {
            abort_handle.abort();
            return Err("Tool execution cancelled".to_owned());
        }
        res = tokio::time::timeout(Duration::from_millis(timeout_ms), &mut handle) => {
            if res.is_err() {
                abort_handle.abort();
            }
            res
        }
    };

    match joined {
        Ok(Ok(Ok(out))) => Ok(out),
        Ok(Ok(Err(err))) => Err(err.to_string()),
        Ok(Err(join_err)) => Err(format!("Tool task panicked/aborted: {join_err}")),
        Err(_) => Err(format!("Tool timed out after {timeout_ms}ms")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aanya_policy::PolicyOptions;
    use aanya_types::{Tier, ToolAnnotations, ToolCallId};

    struct PanicTool(ToolSpec);
    impl Tool for PanicTool {
        fn spec(&self) -> &ToolSpec {
            &self.0
        }
        fn call(
            &self,
            _ctx: ToolCtx,
            _input: serde_json::Value,
        ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async move {
                // Intentionally trigger an async task failure via explicit panic in test only.
                #[allow(clippy::panic)]
                {
                    panic!("simulated tool bug");
                }
            })
        }
    }

    #[tokio::test]
    async fn panicking_tool_is_isolated_as_error_result() {
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(PanicTool(ToolSpec {
            name: "test.panic".to_owned(),
            alias: "test_panic".to_owned(),
            description: "Panics".to_owned(),
            short_description: None,
            input_schema: serde_json::json!({"type": "object"}),
            annotations: ToolAnnotations::default(),
            category: "test".to_owned(),
            tool_group: None,
            tainted_output: None,
            tier: Tier::ReadOnly,
            timeout_ms: 5000,
        })));
        let gate = PermissionGate::new(&PolicyOptions::default());
        let call = ToolCall {
            id: ToolCallId::from("c1"),
            name: "test_panic".to_owned(),
            args: BTreeMap::new(),
        };
        let res = execute_tool_call(&reg, &gate, None, &call, CancellationToken::new()).await;
        assert_eq!(res.is_error, Some(true));
        assert!(res.content.contains("panicked"));
    }
}
