//! Provider abstraction, Ollama streaming client, tool-call repair pipeline, and model scheduler.
//!
//! Per `plan-rust-migration.md` M3, cloud providers live behind the `cloud-providers`
//! Cargo feature (disabled by default and never enabled in eval/CI builds).

pub mod ollama;
pub mod repair;
pub mod scheduler;
pub mod scripted;

use aanya_types::{Message, ModelCapabilities, ProviderErrorCode, ProviderId, ToolCall, ToolSpec};
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Error)]
#[error("{message}")]
pub struct ProviderError {
    pub code: ProviderErrorCode,
    pub provider: ProviderId,
    pub message: String,
    pub retryable: bool,
    pub is_oom: bool,
}

impl ProviderError {
    pub fn new(code: ProviderErrorCode, provider: ProviderId, message: impl Into<String>) -> Self {
        let retryable = matches!(
            code,
            ProviderErrorCode::RateLimit
                | ProviderErrorCode::Server
                | ProviderErrorCode::Network
                | ProviderErrorCode::Timeout
        );
        let msg = message.into();
        let is_oom = msg.to_lowercase().contains("out of memory")
            || msg.to_lowercase().contains("cuda")
            || msg.to_lowercase().contains("prompt too long");
        Self {
            code,
            provider,
            message: msg,
            retryable,
            is_oom,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    #[serde(default)]
    pub prompt_eval_count: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub num_ctx: Option<u32>,
    pub num_gpu: Option<i32>,
    pub keep_alive: Option<String>,
    pub temperature: Option<f64>,
    pub json_schema: Option<serde_json::Value>,
    pub think: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatChunk {
    pub delta: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<ChatUsage>,
    pub done: bool,
}

/// Unified async provider interface.
pub trait Provider: Send + Sync {
    fn id(&self) -> ProviderId;
    fn capabilities(&self, model: &str) -> ModelCapabilities;
    fn chat_stream(
        &self,
        req: ChatRequest,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<BoxStream<'_, Result<ChatChunk, ProviderError>>, ProviderError>>;
    fn list_models(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>>;
    fn health(&self) -> BoxFuture<'_, Result<bool, ProviderError>>;
    fn embed<'a>(
        &'a self,
        model: &'a str,
        input: &'a str,
    ) -> BoxFuture<'a, Result<Vec<f32>, ProviderError>>;
}
