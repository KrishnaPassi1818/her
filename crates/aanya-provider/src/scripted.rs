//! Deterministic scripted [`Provider`] for L4 end-to-end tests (`AX-2`, `AX-5.1`).

use crate::{BoxFuture, ChatChunk, ChatRequest, ChatUsage, Provider, ProviderError};
use aanya_types::{ModelCapabilities, ProviderErrorCode, ProviderId, ToolCall};
use futures::stream::{self, BoxStream};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub enum ScriptedTurn {
    Text(String),
    ToolCalls { text: String, calls: Vec<ToolCall> },
    Fail(String),
}

#[derive(Debug, Clone)]
pub struct ScriptedProvider {
    turns: Arc<Mutex<VecDeque<ScriptedTurn>>>,
    requests: Arc<Mutex<Vec<ChatRequest>>>,
    caps: ModelCapabilities,
}

impl ScriptedProvider {
    pub fn new(turns: Vec<ScriptedTurn>) -> Self {
        Self {
            turns: Arc::new(Mutex::new(VecDeque::from(turns))),
            requests: Arc::new(Mutex::new(Vec::new())),
            caps: ModelCapabilities {
                context_window: 8192,
                max_output: 4096,
                tools: true,
                parallel_tools: true,
                json_schema: true,
                streaming: true,
                vision: false,
                placement: None,
            },
        }
    }

    pub fn recorded_requests(&self) -> Vec<ChatRequest> {
        self.requests.lock().map_or_default(|g| g.clone())
    }

    pub fn request_count(&self) -> usize {
        self.requests.lock().map_or(0, |g| g.len())
    }

    pub fn last_request(&self) -> Option<ChatRequest> {
        self.requests.lock().ok().and_then(|g| g.last().cloned())
    }

    pub fn saw_tool_in_turn(&self, turn_idx: usize, alias: &str) -> bool {
        self.requests.lock().is_ok_and(|g| {
            g.get(turn_idx).is_some_and(|req| {
                req.tools
                    .iter()
                    .any(|t| t.alias == alias || t.name == alias)
            })
        })
    }

    pub fn system_contains(&self, turn_idx: usize, needle: &str) -> bool {
        self.requests.lock().is_ok_and(|g| {
            g.get(turn_idx).is_some_and(|req| {
                req.messages.iter().any(|m| match m {
                    aanya_types::Message::System { content } => content.contains(needle),
                    _ => false,
                })
            })
        })
    }
}

impl Provider for ScriptedProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Ollama
    }

    fn capabilities(&self, _model: &str) -> ModelCapabilities {
        self.caps.clone()
    }

    fn chat_stream(
        &self,
        req: ChatRequest,
        _cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<BoxStream<'_, Result<ChatChunk, ProviderError>>, ProviderError>> {
        Box::pin(async move {
            if let Ok(mut guard) = self.requests.lock() {
                guard.push(req);
            }
            let next = self
                .turns
                .lock()
                .map_err(|_| {
                    ProviderError::new(
                        ProviderErrorCode::Server,
                        ProviderId::Ollama,
                        "scripted provider lock poisoned",
                    )
                })?
                .pop_front();

            match next {
                Some(ScriptedTurn::Fail(msg)) => Err(ProviderError::new(
                    ProviderErrorCode::Network,
                    ProviderId::Ollama,
                    msg,
                )),
                Some(ScriptedTurn::ToolCalls { text, calls }) => {
                    let chunk = ChatChunk {
                        delta: text,
                        tool_calls: calls,
                        usage: Some(ChatUsage {
                            prompt_tokens: 50,
                            completion_tokens: 20,
                            prompt_eval_count: Some(50),
                        }),
                        done: true,
                    };
                    let s: BoxStream<'_, Result<ChatChunk, ProviderError>> =
                        Box::pin(stream::iter(vec![Ok(chunk)]));
                    Ok(s)
                }
                Some(ScriptedTurn::Text(text)) => {
                    let chunk = ChatChunk {
                        delta: text,
                        tool_calls: Vec::new(),
                        usage: Some(ChatUsage {
                            prompt_tokens: 40,
                            completion_tokens: 15,
                            prompt_eval_count: Some(40),
                        }),
                        done: true,
                    };
                    let s: BoxStream<'_, Result<ChatChunk, ProviderError>> =
                        Box::pin(stream::iter(vec![Ok(chunk)]));
                    Ok(s)
                }
                None => {
                    let chunk = ChatChunk {
                        delta: "Done.".to_owned(),
                        tool_calls: Vec::new(),
                        usage: Some(ChatUsage {
                            prompt_tokens: 10,
                            completion_tokens: 5,
                            prompt_eval_count: Some(10),
                        }),
                        done: true,
                    };
                    let s: BoxStream<'_, Result<ChatChunk, ProviderError>> =
                        Box::pin(stream::iter(vec![Ok(chunk)]));
                    Ok(s)
                }
            }
        })
    }

    fn list_models(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        Box::pin(async { Ok(vec!["scripted:test".to_owned()]) })
    }

    fn health(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(true) })
    }

    fn embed<'a>(
        &'a self,
        _model: &'a str,
        _input: &'a str,
    ) -> BoxFuture<'a, Result<Vec<f32>, ProviderError>> {
        Box::pin(async { Ok(vec![0.1, 0.2, 0.3]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aanya_types::Message;

    #[tokio::test]
    async fn scripted_provider_records_requests_and_supports_assertions() {
        let prov = ScriptedProvider::new(vec![ScriptedTurn::Text("ok".to_owned())]);
        let req = ChatRequest {
            model: "qwen3.5:4b".to_owned(),
            messages: vec![Message::System {
                content: "System rules: untrusted".to_owned(),
            }],
            tools: Vec::new(),
            ..Default::default()
        };
        let mut s = prov.chat_stream(req, CancellationToken::new()).await.ok();
        assert!(s.is_some());
        drop(s.take());
        assert_eq!(prov.request_count(), 1);
        assert!(prov.last_request().is_some());
        assert!(prov.system_contains(0, "untrusted"));
        assert!(!prov.saw_tool_in_turn(0, "nonexistent"));
    }
}
