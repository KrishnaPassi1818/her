use crate::{BoxFuture, ChatChunk, ChatRequest, ChatUsage, Provider, ProviderError};
use aanya_types::{
    Message, ModelCapabilities, ModelPlacement, ProviderErrorCode, ProviderId, ToolCall,
    ToolCallId, ToolSpec,
};
use bytes::Bytes;
use futures::stream::{self, BoxStream, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct OllamaConfig {
    pub base_url: String,
    pub timeout: Duration,
    pub max_retries: u32,
}

impl Default for OllamaConfig {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:11434".to_owned(),
            timeout: Duration::from_secs(120),
            max_retries: 2,
        }
    }
}

pub struct OllamaProvider {
    client: Client,
    cfg: OllamaConfig,
}

impl OllamaProvider {
    pub fn new(cfg: OllamaConfig) -> Result<Self, ProviderError> {
        let client = Client::builder()
            .timeout(cfg.timeout)
            .build()
            .map_err(|e| {
                ProviderError::new(
                    ProviderErrorCode::Network,
                    ProviderId::Ollama,
                    e.to_string(),
                )
            })?;
        Ok(Self { client, cfg })
    }

    /// Queries `/api/show` for model metadata (parameter count, family, context window).
    pub async fn inspect_model(&self, model: &str) -> Result<serde_json::Value, ProviderError> {
        let url = format!("{}/api/show", self.cfg.base_url.trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .json(&serde_json::json!({ "name": model }))
            .send()
            .await
            .map_err(|e| {
                ProviderError::new(
                    ProviderErrorCode::Network,
                    ProviderId::Ollama,
                    e.to_string(),
                )
            })?;
        if !resp.status().is_success() {
            return Err(ProviderError::new(
                ProviderErrorCode::Server,
                ProviderId::Ollama,
                format!("HTTP {} from /api/show", resp.status()),
            ));
        }
        resp.json().await.map_err(|e| {
            ProviderError::new(ProviderErrorCode::Server, ProviderId::Ollama, e.to_string())
        })
    }
}

#[derive(Serialize)]
struct OllamaMessage<'a> {
    role: &'a str,
    content: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<OllamaMsgToolCall<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_name: Option<&'a str>,
}

#[derive(Serialize)]
struct OllamaMsgToolCall<'a> {
    function: OllamaMsgToolFn<'a>,
}

#[derive(Serialize)]
struct OllamaMsgToolFn<'a> {
    name: &'a str,
    arguments: &'a BTreeMap<String, serde_json::Value>,
}

#[derive(Serialize)]
struct OllamaTool<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    function: OllamaToolFn<'a>,
}

#[derive(Serialize)]
struct OllamaToolFn<'a> {
    name: &'a str,
    description: &'a str,
    parameters: &'a serde_json::Value,
}

#[derive(Serialize)]
struct OllamaOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    num_ctx: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_gpu: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
}

#[derive(Serialize)]
struct OllamaChatPayload<'a> {
    model: &'a str,
    messages: Vec<OllamaMessage<'a>>,
    stream: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<OllamaTool<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    keep_alive: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<&'a serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    think: Option<bool>,
    options: OllamaOptions,
}

#[derive(Deserialize)]
struct OllamaStreamLine {
    #[serde(default)]
    message: Option<OllamaRespMessage>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    prompt_eval_count: Option<u64>,
    #[serde(default)]
    eval_count: Option<u64>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct OllamaRespMessage {
    #[serde(default)]
    content: String,
    /// Ollama thinking models emit reasoning here; kept isolated from `ChatChunk.delta`
    /// so private chain-of-thought is never surfaced as user output.
    #[serde(default)]
    #[allow(dead_code)]
    thinking: String,
    #[serde(default)]
    tool_calls: Vec<OllamaRespToolCall>,
}

#[derive(Deserialize)]
struct OllamaRespToolCall {
    function: OllamaRespFn,
}

#[derive(Deserialize)]
struct OllamaRespFn {
    name: String,
    #[serde(default)]
    arguments: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct OllamaTagsResp {
    #[serde(default)]
    models: Vec<OllamaTagEntry>,
}

#[derive(Deserialize)]
struct OllamaTagEntry {
    name: String,
}

#[derive(Deserialize)]
struct OllamaEmbedResp {
    embedding: Vec<f32>,
}

fn map_messages(msgs: &[Message]) -> Vec<OllamaMessage<'_>> {
    msgs.iter()
        .map(|m| match m {
            Message::System { content } => OllamaMessage {
                role: "system",
                content,
                tool_calls: None,
                tool_name: None,
            },
            Message::User { content, .. } => OllamaMessage {
                role: "user",
                content,
                tool_calls: None,
                tool_name: None,
            },
            Message::Assistant {
                content,
                tool_calls,
            } => OllamaMessage {
                role: "assistant",
                content,
                tool_calls: tool_calls.as_ref().filter(|v| !v.is_empty()).map(|calls| {
                    calls
                        .iter()
                        .map(|tc| OllamaMsgToolCall {
                            function: OllamaMsgToolFn {
                                name: &tc.name,
                                arguments: &tc.args,
                            },
                        })
                        .collect()
                }),
                tool_name: None,
            },
            Message::Tool { content, name, .. } => OllamaMessage {
                role: "tool",
                content,
                tool_calls: None,
                tool_name: Some(name.as_str()),
            },
        })
        .collect()
}

fn map_tools(tools: &[ToolSpec]) -> Vec<OllamaTool<'_>> {
    tools
        .iter()
        .map(|t| OllamaTool {
            kind: "function",
            function: OllamaToolFn {
                name: &t.alias,
                description: t.short_description.as_deref().unwrap_or(&t.description),
                parameters: &t.input_schema,
            },
        })
        .collect()
}

fn parse_ndjson_line(line: &[u8], call_seq: &mut u64) -> Result<Option<ChatChunk>, ProviderError> {
    let trimmed = std::str::from_utf8(line)
        .map_err(|e| {
            ProviderError::new(ProviderErrorCode::Server, ProviderId::Ollama, e.to_string())
        })?
        .trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed: OllamaStreamLine = serde_json::from_str(trimmed).map_err(|e| {
        ProviderError::new(
            ProviderErrorCode::Server,
            ProviderId::Ollama,
            format!("invalid ollama json: {e}"),
        )
    })?;
    if let Some(err) = parsed.error {
        return Err(ProviderError::new(
            ProviderErrorCode::Server,
            ProviderId::Ollama,
            err,
        ));
    }
    let mut delta = String::new();
    let mut tool_calls = Vec::new();
    if let Some(msg) = parsed.message {
        delta = msg.content;
        for tc in msg.tool_calls {
            *call_seq += 1;
            tool_calls.push(ToolCall {
                id: ToolCallId::from(format!("ollama_tc_{call_seq}")),
                name: tc.function.name,
                args: tc.function.arguments,
            });
        }
    }
    let usage = if parsed.done {
        Some(ChatUsage {
            prompt_tokens: parsed.prompt_eval_count.unwrap_or(0),
            completion_tokens: parsed.eval_count.unwrap_or(0),
            prompt_eval_count: parsed.prompt_eval_count,
        })
    } else {
        None
    };
    Ok(Some(ChatChunk {
        delta,
        tool_calls,
        usage,
        done: parsed.done,
    }))
}

impl Provider for OllamaProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Ollama
    }

    fn capabilities(&self, _model: &str) -> ModelCapabilities {
        ModelCapabilities {
            context_window: 8192,
            max_output: 4096,
            tools: true,
            parallel_tools: false,
            json_schema: true,
            streaming: true,
            vision: false,
            placement: Some(ModelPlacement::Gpu),
        }
    }

    fn chat_stream(
        &self,
        req: ChatRequest,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<BoxStream<'_, Result<ChatChunk, ProviderError>>, ProviderError>> {
        Box::pin(async move {
            let url = format!("{}/api/chat", self.cfg.base_url.trim_end_matches('/'));
            let payload = OllamaChatPayload {
                model: &req.model,
                messages: map_messages(&req.messages),
                stream: true,
                tools: map_tools(&req.tools),
                keep_alive: req.keep_alive.as_deref(),
                format: req.json_schema.as_ref(),
                think: req.think,
                options: OllamaOptions {
                    num_ctx: req.num_ctx,
                    num_gpu: req.num_gpu,
                    temperature: req.temperature,
                },
            };

            let resp = tokio::select! {
                () = cancel.cancelled() => {
                    return Err(ProviderError::new(ProviderErrorCode::Unknown, ProviderId::Ollama, "request cancelled"));
                }
                res = self.client.post(&url).json(&payload).send() => {
                    res.map_err(|e| ProviderError::new(ProviderErrorCode::Network, ProviderId::Ollama, e.to_string()))?
                }
            };

            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                let code = if status.as_u16() == 400 {
                    ProviderErrorCode::BadRequest
                } else {
                    ProviderErrorCode::Server
                };
                return Err(ProviderError::new(
                    code,
                    ProviderId::Ollama,
                    format!("HTTP {status}: {body}"),
                ));
            }

            let byte_stream = resp.bytes_stream();
            let s = stream::unfold(
                (byte_stream, Vec::<u8>::new(), 0_u64, cancel),
                |(mut bs, mut buf, mut seq, cancel)| async move {
                    loop {
                        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                            let line: Vec<u8> = buf.drain(..=pos).collect();
                            match parse_ndjson_line(&line, &mut seq) {
                                Ok(Some(chunk)) => {
                                    return Some((Ok(chunk), (bs, buf, seq, cancel)));
                                }
                                Ok(None) => continue,
                                Err(e) => return Some((Err(e), (bs, buf, seq, cancel))),
                            }
                        }
                        tokio::select! {
                            () = cancel.cancelled() => {
                                return Some((
                                    Err(ProviderError::new(ProviderErrorCode::Unknown, ProviderId::Ollama, "stream cancelled")),
                                    (bs, buf, seq, cancel),
                                ));
                            }
                            next = bs.next() => match next {
                                Some(Ok(bytes)) => {
                                    let b: Bytes = bytes;
                                    buf.extend_from_slice(&b);
                                }
                                Some(Err(e)) => {
                                    return Some((
                                        Err(ProviderError::new(ProviderErrorCode::Network, ProviderId::Ollama, e.to_string())),
                                        (bs, buf, seq, cancel),
                                    ));
                                }
                                None => {
                                    if !buf.is_empty() {
                                        let tail = std::mem::take(&mut buf);
                                        if let Ok(Some(chunk)) = parse_ndjson_line(&tail, &mut seq) {
                                            return Some((Ok(chunk), (bs, buf, seq, cancel)));
                                        }
                                    }
                                    return None;
                                }
                            }
                        }
                    }
                },
            );

            Ok(s.boxed())
        })
    }

    fn list_models(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        Box::pin(async move {
            let url = format!("{}/api/tags", self.cfg.base_url.trim_end_matches('/'));
            let resp = self.client.get(&url).send().await.map_err(|e| {
                ProviderError::new(
                    ProviderErrorCode::Network,
                    ProviderId::Ollama,
                    e.to_string(),
                )
            })?;
            let parsed: OllamaTagsResp = resp.json().await.map_err(|e| {
                ProviderError::new(ProviderErrorCode::Server, ProviderId::Ollama, e.to_string())
            })?;
            Ok(parsed.models.into_iter().map(|m| m.name).collect())
        })
    }

    fn health(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async move { Ok(self.list_models().await.is_ok()) })
    }

    fn embed<'a>(
        &'a self,
        model: &'a str,
        input: &'a str,
    ) -> BoxFuture<'a, Result<Vec<f32>, ProviderError>> {
        Box::pin(async move {
            let url = format!("{}/api/embeddings", self.cfg.base_url.trim_end_matches('/'));
            let resp = self
                .client
                .post(&url)
                .json(&serde_json::json!({ "model": model, "prompt": input }))
                .send()
                .await
                .map_err(|e| {
                    ProviderError::new(
                        ProviderErrorCode::Network,
                        ProviderId::Ollama,
                        e.to_string(),
                    )
                })?;
            let parsed: OllamaEmbedResp = resp.json().await.map_err(|e| {
                ProviderError::new(ProviderErrorCode::Server, ProviderId::Ollama, e.to_string())
            })?;
            Ok(parsed.embedding)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aanya_testkit::MockOllamaServer;
    use aanya_types::Message;

    #[tokio::test]
    async fn streams_from_mock_ollama_server() {
        let Ok(srv) = MockOllamaServer::start("hello from mock ollama").await else {
            return;
        };
        let provider = OllamaProvider::new(OllamaConfig {
            base_url: srv.base_url(),
            ..Default::default()
        });
        assert!(provider.is_ok());
        if let Ok(p) = provider {
            let models = p.list_models().await;
            assert!(matches!(models, Ok(ref m) if m.contains(&"qwen3.5:4b".to_owned())));

            let stream = p
                .chat_stream(
                    ChatRequest {
                        model: "qwen3.5:4b".to_owned(),
                        messages: vec![Message::User {
                            content: "hi".to_owned(),
                            parts: None,
                        }],
                        ..Default::default()
                    },
                    CancellationToken::new(),
                )
                .await;
            assert!(stream.is_ok());
            if let Ok(mut s) = stream {
                let first = s.next().await;
                assert!(matches!(first, Some(Ok(ref c)) if c.delta == "hello from mock ollama"));
            }
        }
    }

    #[test]
    fn thinking_field_never_leaks_into_delta_and_history_serializes_tool_calls() {
        let line = br#"{"message":{"role":"assistant","content":"Final answer","thinking":"private cot"},"done":false}"#;
        let mut seq = 0;
        let parsed = parse_ndjson_line(line, &mut seq);
        assert!(
            matches!(parsed, Ok(Some(ref c)) if c.delta == "Final answer" && !c.delta.contains("private cot"))
        );

        let mut args = BTreeMap::new();
        args.insert("path".to_owned(), serde_json::json!("README.md"));
        let msgs = vec![
            Message::Assistant {
                content: String::new(),
                tool_calls: Some(vec![ToolCall {
                    id: ToolCallId::from("1"),
                    name: "fs_read_file".to_owned(),
                    args,
                }]),
            },
            Message::Tool {
                call_id: ToolCallId::from("1"),
                name: "fs_read_file".to_owned(),
                content: "ok".to_owned(),
                is_error: Some(false),
            },
        ];
        let payload = OllamaChatPayload {
            model: "qwen3.5:4b",
            messages: map_messages(&msgs),
            stream: true,
            tools: Vec::new(),
            keep_alive: None,
            format: None,
            think: Some(true),
            options: OllamaOptions {
                num_ctx: Some(8192),
                num_gpu: None,
                temperature: Some(0.15),
            },
        };
        if let Ok(encoded) = serde_json::to_value(&payload) {
            assert_eq!(
                encoded.get("think").and_then(serde_json::Value::as_bool),
                Some(true)
            );
            assert_eq!(
                encoded
                    .get("messages")
                    .and_then(|m| m.get(0))
                    .and_then(|m| m.get("tool_calls"))
                    .and_then(|tc| tc.get(0))
                    .and_then(|tc| tc.get("function"))
                    .and_then(|f| f.get("name"))
                    .and_then(serde_json::Value::as_str),
                Some("fs_read_file")
            );
            assert_eq!(
                encoded
                    .get("messages")
                    .and_then(|m| m.get(1))
                    .and_then(|m| m.get("tool_name"))
                    .and_then(serde_json::Value::as_str),
                Some("fs_read_file")
            );
        } else {
            unreachable!("payload serialization failed");
        }
    }
}
