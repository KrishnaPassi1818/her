//! Deterministic context handoff packet generation (`R-P2-04`).

use aanya_types::Message;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffPacket {
    pub generation: u32,
    pub goal: String,
    pub facts: Vec<String>,
    pub decisions: Vec<String>,
}

/// Triggers handoff when used tokens reach >= 70% of `max_ctx`.
pub fn should_trigger_handoff(used_tokens: u32, max_ctx: u32) -> bool {
    if max_ctx == 0 {
        return false;
    }
    u64::from(used_tokens) * 100 >= u64::from(max_ctx) * 70
}

/// Deterministic fallback snapshot builder when no compactor model is available.
pub fn build_deterministic_snapshot(
    messages: &[Message],
    goal: impl Into<String>,
    generation: u32,
) -> HandoffPacket {
    let facts: Vec<String> = messages
        .iter()
        .filter_map(|m| match m {
            Message::User { content, .. } => Some(content.chars().take(200).collect()),
            _ => None,
        })
        .take(4)
        .collect();

    let all_decisions: Vec<String> = messages
        .iter()
        .filter_map(|m| match m {
            Message::Assistant { content, .. } if !content.trim().is_empty() => {
                Some(content.chars().take(250).collect())
            }
            _ => None,
        })
        .collect();
    let start = all_decisions.len().saturating_sub(2);
    let decisions = all_decisions.get(start..).unwrap_or(&[]).to_vec();

    HandoffPacket {
        generation,
        goal: goal.into(),
        facts,
        decisions,
    }
}
