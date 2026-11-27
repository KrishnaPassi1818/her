//! CDP browser automation, ref-based accessibility/DOM snapshot, exploration ledger, and G5 guard (`R-P5-03`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;
use tokio_tungstenite::connect_async;

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("CDP WebSocket error: {0}")]
    WebSocket(#[from] Box<tokio_tungstenite::tungstenite::Error>),
    #[error("CDP JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("destructive control blocked by G5 guard: {0}")]
    DestructiveControlBlocked(String),
}

/// Ref-indexed interactive element extracted from CDP Accessibility/DOM trees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotNode {
    pub r#ref: String,
    pub role: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomRefSnapshot {
    pub url: String,
    pub title: String,
    pub nodes: Vec<SnapshotNode>,
    pub truncated: bool,
}

impl DomRefSnapshot {
    /// Formats a token-capped snapshot for prompt injection.
    pub fn format_capped(&self, max_chars: usize) -> String {
        let mut out = format!("URL: {}\nTitle: {}\nElements:\n", self.url, self.title);
        for n in &self.nodes {
            let line = format!("  [{}] {} \"{}\"\n", n.r#ref, n.role, n.label);
            if out.len() + line.len() > max_chars {
                out.push_str("  ...[truncated]\n");
                break;
            }
            out.push_str(&line);
        }
        out
    }
}

/// G5 destructive-control guard: blocks delete/reset/pay/purchase controls during exploration.
pub fn is_destructive_control(label: &str) -> bool {
    let low = label.to_lowercase();
    [
        "delete",
        "remove account",
        "reset",
        "pay now",
        "purchase",
        "checkout",
        "destroy",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

/// Tracks visited `(url, control_ref)` pairs for autonomous exploration (`explore.*`).
#[derive(Debug, Default, Clone)]
pub struct ExplorationLedger {
    visited_keys: BTreeSet<String>,
    events: Vec<(String, String, String)>,
}

impl ExplorationLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a visited control; returns `false` if already visited (revisit detection).
    pub fn record(&mut self, url: &str, control_ref: &str, label: &str) -> bool {
        let key = format!("{url}::{control_ref}");
        let is_new = self.visited_keys.insert(key);
        if is_new {
            self.events
                .push((url.to_owned(), control_ref.to_owned(), label.to_owned()));
        }
        is_new
    }

    pub fn visited_count(&self) -> usize {
        self.visited_keys.len()
    }
}

/// Verifies a CDP WebSocket endpoint is reachable.
pub async fn probe_cdp_endpoint(ws_url: &str) -> Result<(), BrowserError> {
    let (mut stream, _) = connect_async(ws_url).await.map_err(Box::new)?;
    let _ = stream.close(None).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g5_guard_and_exploration_ledger_and_snapshot_cap() {
        assert!(is_destructive_control("Delete Account"));
        assert!(!is_destructive_control("Next Page"));

        let mut ledger = ExplorationLedger::new();
        assert!(ledger.record("http://localhost:8080/home", "r1", "Next Page"));
        assert!(!ledger.record("http://localhost:8080/home", "r1", "Next Page"));
        assert_eq!(ledger.visited_count(), 1);

        let snap = DomRefSnapshot {
            url: "http://localhost:8080".to_owned(),
            title: "Home".to_owned(),
            nodes: vec![SnapshotNode {
                r#ref: "r1".to_owned(),
                role: "button".to_owned(),
                label: "Submit".to_owned(),
            }],
            truncated: false,
        };
        assert!(snap.format_capped(500).contains("[r1] button \"Submit\""));
    }
}
