use crate::ids::{Tier, ToolCallId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Events emitted from `aanya-agent` / `Session` to frontends (and `--output-format stream-json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Init {
        model: String,
        max_ctx: u32,
        tier: String,
        is_local: bool,
        cwd: String,
        role: String,
    },
    Message {
        id: String,
        role: String,
        content: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    Chunk {
        delta: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tokens_per_sec: Option<f64>,
    },
    ToolCall {
        id: ToolCallId,
        name: String,
        args: BTreeMap<String, serde_json::Value>,
    },
    ToolResult {
        call_id: ToolCallId,
        is_error: bool,
        content: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    Status {
        used_tokens: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        tokens_per_sec: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_ctx: Option<u32>,
    },
    Warning {
        message: String,
    },
    ApprovalRequest {
        id: String,
        tool_name: String,
        args: BTreeMap<String, serde_json::Value>,
        tier: Tier,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Finish {
        response: String,
        total_tokens: u64,
    },
    Error {
        message: String,
    },
    Clear,
    Exit,
}

/// Commands sent from frontends into `Session::send`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionCommand {
    UserInput {
        text: String,
    },
    ApprovalDecision {
        request_id: String,
        decision: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        edited_args: Option<BTreeMap<String, serde_json::Value>>,
    },
    Interrupt,
    Exit,
}
