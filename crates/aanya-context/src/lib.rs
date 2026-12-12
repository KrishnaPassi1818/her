//! Append-only history store, token accounting, truncation, blob offload, and handoff.

pub mod blobs;
pub mod handoff;

use aanya_types::{Message, TokenCount, ToolSpec};
use std::sync::Arc;

pub use blobs::{BlobError, BlobGrepResult, BlobMetadata, BlobReadResult, BlobStore};
pub use handoff::{HandoffPacket, build_deterministic_snapshot, should_trigger_handoff};

/// Fast character-based fallback token estimator (~4 chars/token + 4 overhead).
pub fn estimate_text_tokens(text: &str) -> TokenCount {
    TokenCount::new((text.len() as u64).div_ceil(4) + 4)
}

pub fn estimate_message_tokens(msg: &Message) -> TokenCount {
    let text = match msg {
        Message::System { content }
        | Message::User { content, .. }
        | Message::Assistant { content, .. }
        | Message::Tool { content, .. } => content.as_str(),
    };
    estimate_text_tokens(text)
}

/// Append-only history store using `Arc<Message>` so prompt assembly avoids cloning payloads.
#[derive(Debug, Default, Clone)]
pub struct HistoryStore {
    entries: Vec<Arc<Message>>,
}

impl HistoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, msg: Message) {
        self.entries.push(Arc::new(msg));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn as_slice(&self) -> &[Arc<Message>] {
        &self.entries
    }
}

#[derive(Debug, Clone)]
pub struct ContextConfig {
    pub max_ctx: u32,
    pub reserve_tokens: u32,
    pub stub_tool_threshold_chars: usize,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            max_ctx: 8192,
            reserve_tokens: 1024,
            stub_tool_threshold_chars: 1200,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreparedContext {
    pub messages: Vec<Message>,
    pub estimated_tokens: u64,
    pub applied_strategies: Vec<String>,
}

pub struct ContextManager {
    cfg: ContextConfig,
}

impl ContextManager {
    pub fn new(cfg: ContextConfig) -> Self {
        Self { cfg }
    }

    /// Fits `system_prompt` + `tools` + `history` within `max_ctx - reserve_tokens`.
    pub fn prepare_context(
        &self,
        system_prompt: &str,
        tools: &[ToolSpec],
        history: &[Message],
    ) -> PreparedContext {
        let budget = u64::from(self.cfg.max_ctx.saturating_sub(self.cfg.reserve_tokens));
        let sys_tokens = estimate_text_tokens(system_prompt).get();
        let tools_tokens: u64 = tools
            .iter()
            .map(|t| estimate_text_tokens(&t.description).get() + 16)
            .sum();

        let mut working: Vec<Message> = history.to_vec();
        let mut strategies = Vec::new();

        let calc_total = |msgs: &[Message]| -> u64 {
            sys_tokens
                + tools_tokens
                + msgs
                    .iter()
                    .map(|m| estimate_message_tokens(m).get())
                    .sum::<u64>()
        };

        // 1. Observation masking / stubbing of older large tool results
        if calc_total(&working) > budget && working.len() > 2 {
            let cutoff = working.len().saturating_sub(2);
            let mut stubbed = false;
            for msg in working.get_mut(..cutoff).unwrap_or(&mut []) {
                if let Message::Tool { name, content, .. } = msg
                    && content.len() > self.cfg.stub_tool_threshold_chars
                {
                    let len = content.len();
                    *content = format!("[stubbed tool result for {name}; original {len} chars]");
                    stubbed = true;
                }
            }
            if stubbed {
                strategies.push("stub_old_tool_results".to_owned());
            }
        }

        // 2. Hard truncation from oldest turns (preserving at least the latest user/assistant turn)
        let mut dropped = 0_usize;
        while calc_total(&working) > budget && working.len() > 1 {
            working.remove(0);
            dropped += 1;
        }
        if dropped > 0 {
            strategies.push(format!("truncate_oldest:{dropped}"));
        }

        let mut messages = Vec::with_capacity(working.len() + 1);
        if !system_prompt.is_empty() {
            messages.push(Message::System {
                content: system_prompt.to_owned(),
            });
        }
        messages.extend(working);

        let estimated_tokens = calc_total(messages.get(1..).unwrap_or(&[]));
        PreparedContext {
            messages,
            estimated_tokens,
            applied_strategies: strategies,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_manager_never_exceeds_budget_when_truncatable() {
        let cm = ContextManager::new(ContextConfig {
            max_ctx: 512,
            reserve_tokens: 128,
            stub_tool_threshold_chars: 100,
        });
        let history: Vec<Message> = (0..12)
            .map(|i| Message::User {
                content: format!("Turn {i}: {}", "word ".repeat(30)),
                parts: None,
            })
            .collect();
        let prep = cm.prepare_context("System rules.", &[], &history);
        assert!(prep.messages.len() < history.len());
        assert!(prep.estimated_tokens <= 384);
        assert_ne!(prep.applied_strategies, Vec::<String>::new());
    }

    #[test]
    fn blob_store_offload_read_and_grep() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let store = BlobStore::new(tmp.path(), 50);
        let big = "alpha\nbeta\nrow_0100: target\ngamma\n".repeat(4);
        assert!(store.should_offload(&big));
        let meta = store.store(&big);
        assert!(meta.is_ok());
        if let Ok(m) = meta {
            let read = store.read(&m.handle, 2, Some(3));
            assert!(matches!(read, Ok(r) if r.content.contains("beta")));
            let grep = store.grep(&m.handle, "row_0100", 5);
            assert!(matches!(grep, Ok(g) if g.count == 4));
        }
    }
}
