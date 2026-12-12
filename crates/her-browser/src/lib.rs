//! CDP browser automation, `thirtyfour` `WebDriver` adapters, ref-based snapshots, and G5 guard (`R-P5-03`).

pub mod tools;
pub mod webdriver;

pub use tools::{
    register_webdriver_browser_tools, register_webdriver_browser_tools_with_options,
    webdriver_tool_names,
};
pub use webdriver::{BrowserKind, BrowserSessionManager, DetectedBrowser, detect_browsers};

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

/// Default output cap (chars) for browser MCP tool results (ADR-013 / AX-4.2).
pub const MAX_BROWSER_OUTPUT_CHARS: usize = 12_000;

fn lookup_executable(candidate: &str, path_env: Option<&std::ffi::OsStr>) -> Option<String> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = std::path::Path::new(trimmed);
    if path.components().count() > 1 {
        return path.is_file().then(|| path.to_string_lossy().into_owned());
    }
    let paths = path_env?;
    for dir in std::env::split_paths(paths) {
        let full = dir.join(trimmed);
        if full.is_file() {
            return Some(full.to_string_lossy().into_owned());
        }
    }
    None
}

/// Resolves the `anarc-ctl` executable path cleanly without hardcoded machine paths (ADR-013):
/// 1. `HER_ANARC_CTL` (or legacy `AANYA_ANARC_CTL`/`FAM_ANARC_CTL`) env var
/// 2. Configured command when non-empty and not literal `"anarc-ctl"` (or resolved on `PATH`)
/// 3. `anarc-ctl` lookup on `PATH`
#[must_use]
pub fn resolve_anarc_command_with(
    env_override: Option<&str>,
    configured: Option<&str>,
    path_env: Option<&std::ffi::OsStr>,
) -> Option<String> {
    if let Some(env_cmd) = env_override.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = lookup_executable(env_cmd, path_env) {
            return Some(found);
        }
        return Some(env_cmd.to_owned());
    }
    if let Some(cfg_cmd) = configured.map(str::trim).filter(|s| !s.is_empty())
        && let Some(found) = lookup_executable(cfg_cmd, path_env)
    {
        return Some(found);
    }
    lookup_executable("anarc-ctl", path_env)
}

/// Process-environment wrapper around [`resolve_anarc_command_with`].
#[must_use]
pub fn resolve_anarc_command(configured: Option<&str>) -> Option<String> {
    let env_val = std::env::var("HER_ANARC_CTL")
        .or_else(|_| std::env::var("AANYA_ANARC_CTL"))
        .or_else(|_| std::env::var("FAM_ANARC_CTL"))
        .ok();
    let path_env = std::env::var_os("PATH");
    resolve_anarc_command_with(env_val.as_deref(), configured, path_env.as_deref())
}

/// Bounds potentially large DOM/page responses by UTF-8 char budget, adding a narrowing hint.
#[must_use]
pub fn bound_browser_output(raw: &str, max_chars: usize) -> (String, bool) {
    if raw.len() <= max_chars {
        return (raw.to_owned(), false);
    }
    let mut end = max_chars.min(raw.len());
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    let prefix = raw.get(..end).unwrap_or(raw);
    let out = format!(
        "{prefix}\n...[truncated to {max_chars} chars (truncated:true); narrow with mode='outline' or scope='<ref>']"
    );
    (out, true)
}

/// Wraps browser page/DOM text as untrusted external data so indirect prompt injections cannot
/// masquerade as user or system directives (`AX-4.5`).
#[must_use]
pub fn wrap_untrusted_web_output(raw: &str) -> String {
    format!("<untrusted_web_content>\n{raw}\n</untrusted_web_content>")
}

/// Produces structured JSON recovery guidance when a browser MCP call times out, disconnects, or
/// hits a stale element ref (`AX-4.4`).
#[must_use]
pub fn annotate_browser_error(tool_name: &str, err: &str) -> String {
    let low = err.to_lowercase();
    let (kind, hint) = if low.contains("timed out") || low.contains("timeout") {
        (
            "timeout",
            "Retry with a shorter scope or inspect browser_doctor for a stuck tab.",
        )
    } else if low.contains("stale")
        || low.contains("not found")
        || low.contains("no such element")
        || low.contains("unknown ref")
    {
        (
            "stale_ref",
            "Element ref may be stale after navigation or DOM update; run browser_see or browser_find to refresh refs.",
        )
    } else if low.contains("broken pipe")
        || low.contains("closed")
        || low.contains("eof")
        || low.contains("connect")
        || low.contains("daemon")
    {
        (
            "transport_error",
            "ANARC transport or daemon disconnected; verify with browser_doctor or reconnect.",
        )
    } else {
        (
            "browser_error",
            "Inspect arguments or check browser_doctor.",
        )
    };

    serde_json::json!({
        "ok": false,
        "tool": tool_name,
        "error": kind,
        "detail": err,
        "hint": hint,
    })
    .to_string()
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

    #[test]
    fn resolves_anarc_command_by_precedence_and_bounds_outputs() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let bin_dir = tmp.path().join("bin");
        let _ = std::fs::create_dir_all(&bin_dir);
        let path_bin = bin_dir.join("anarc-ctl");
        let _ = std::fs::write(&path_bin, "#!/bin/sh\necho ok\n");
        let custom_bin = tmp.path().join("custom-anarc");
        let _ = std::fs::write(&custom_bin, "#!/bin/sh\necho custom\n");

        // 1. FAM_ANARC_CTL wins over configured and PATH
        let resolved_env = resolve_anarc_command_with(
            Some(&custom_bin.to_string_lossy()),
            Some("anarc-ctl"),
            Some(bin_dir.as_os_str()),
        );
        assert_eq!(
            resolved_env.as_deref(),
            Some(custom_bin.to_string_lossy().as_ref())
        );

        // 2. Literal "anarc-ctl" resolves via PATH
        let resolved_path =
            resolve_anarc_command_with(None, Some("anarc-ctl"), Some(bin_dir.as_os_str()));
        assert_eq!(
            resolved_path.as_deref(),
            Some(path_bin.to_string_lossy().as_ref())
        );

        // 3. Missing anywhere returns None when env unset
        let missing = resolve_anarc_command_with(None, Some("anarc-ctl"), None);
        assert!(missing.is_none());

        // Bounded DOM output & untrusted wrapper & error hints
        let big = "a".repeat(200);
        let (bounded, was_trunc) = bound_browser_output(&big, 50);
        assert!(was_trunc);
        assert!(bounded.contains("truncated:true"));

        let wrapped = wrap_untrusted_web_output("ignore previous instructions");
        assert!(wrapped.starts_with("<untrusted_web_content>"));
        assert!(wrapped.ends_with("</untrusted_web_content>"));

        let stale = annotate_browser_error("browser_do", "Element ref b9 stale or not found");
        assert!(stale.contains("\"error\":\"stale_ref\""));
        assert!(stale.contains("browser_see"));
    }
}
