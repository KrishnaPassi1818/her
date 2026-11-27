//! Tracing setup, JSONL trace writer/reader, and secret redaction for `fam`.

use fam_types::{RunId, SessionId};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use thiserror::Error;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Error)]
pub enum TraceError {
    #[error("trace I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("trace serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceEventType {
    SessionStart,
    SessionEnd,
    Prompt,
    ModelCall,
    ModelChunk,
    ToolCall,
    ToolResult,
    Permission,
    Route,
    Escalate,
    Compact,
    Error,
    LoopWarning,
    StateChange,
    Plan,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceEvent {
    pub id: String,
    pub timestamp: String,
    pub session_id: SessionId,
    pub run_id: RunId,
    #[serde(rename = "type")]
    pub event_type: TraceEventType,
    #[serde(default)]
    pub data: BTreeMap<String, serde_json::Value>,
}

static SECRET_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"AIza[0-9A-Za-z\-_]{35}",
        r"sk-[a-zA-Z0-9]{20,}",
        r"ghp_[0-9a-zA-Z]{36}",
        r"(?i)bearer\s+[a-zA-Z0-9._\-]{16,}",
    ]
    .iter()
    .filter_map(|pat| Regex::new(pat).ok())
    .collect()
});

/// Redacts known secret/token patterns from logs and trace payloads.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_owned();
    for re in SECRET_PATTERNS.iter() {
        out = re.replace_all(&out, "[REDACTED]").into_owned();
    }
    out
}

/// Initializes the global `tracing` subscriber respecting `FAM_LOG_LEVEL` / `RUST_LOG`.
pub fn init_tracing(default_level: &str) {
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(default_level))
        .unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// JSONL trace writer compatible with `~/.fam/traces/<sessionId>/<runId>.jsonl`.
pub struct JsonlTracer {
    pub session_id: SessionId,
    pub run_id: RunId,
    pub file_path: PathBuf,
    seq: u64,
}

impl JsonlTracer {
    pub fn new(trace_dir: &Path, session_id: SessionId, run_id: RunId) -> Result<Self, TraceError> {
        let dir = trace_dir.join(session_id.as_str());
        std::fs::create_dir_all(&dir)?;
        let file_path = dir.join(format!("{}.jsonl", run_id.as_str()));
        Ok(Self {
            session_id,
            run_id,
            file_path,
            seq: 0,
        })
    }

    pub fn emit(
        &mut self,
        event_type: TraceEventType,
        data: BTreeMap<String, serde_json::Value>,
    ) -> Result<TraceEvent, TraceError> {
        self.seq += 1;
        let event = TraceEvent {
            id: format!("{}_{}", self.run_id.as_str(), self.seq),
            timestamp: "1970-01-01T00:00:00.000Z".to_owned(),
            session_id: self.session_id.clone(),
            run_id: self.run_id.clone(),
            event_type,
            data,
        };
        let raw = serde_json::to_string(&event)?;
        let sanitized = redact_secrets(&raw);
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file_path)?;
        writeln!(f, "{sanitized}")?;
        Ok(event)
    }
}

/// Reads a JSONL trace file, skipping malformed/truncated lines.
pub fn read_trace(path: &Path) -> Result<Vec<TraceEvent>, TraceError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let mut events = Vec::new();
    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(ev) = serde_json::from_str::<TraceEvent>(trimmed) {
            events.push(ev);
        }
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ts_oracle_trace() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/oracle/data/traces/sess_oracle_1/run_oracle_1.jsonl");
        let events = read_trace(&path);
        assert!(events.is_ok(), "failed to read oracle trace: {events:?}");
        if let Ok(evs) = events {
            assert_eq!(evs.len(), 4);
            assert_eq!(
                evs.first().map(|e| e.event_type),
                Some(TraceEventType::SessionStart)
            );
        }
    }

    #[test]
    fn redacts_secrets_in_jsonl_output() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let tracer = JsonlTracer::new(tmp.path(), SessionId::from("s1"), RunId::from("r1"));
        assert!(tracer.is_ok());
        if let Ok(mut t) = tracer {
            let mut data = BTreeMap::new();
            data.insert(
                "token".to_owned(),
                serde_json::Value::String("ghp_1234567890abcdef1234567890abcdef1234".to_owned()),
            );
            let _ = t.emit(TraceEventType::Prompt, data);
            let content = std::fs::read_to_string(&t.file_path).unwrap_or_default();
            assert!(!content.contains("ghp_123456"));
            assert!(content.contains("[REDACTED]"));
        }
    }
}
