//! Tracing setup, JSONL trace writer/reader, and secret redaction for `fam`.

use aanya_types::{RunId, SessionId};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};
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

#[derive(Debug, Clone, Default)]
pub struct TraceDetails {
    pub step_id: Option<u64>,
    pub tool_name: Option<String>,
    pub duration_ms: Option<u64>,
    pub status: Option<String>,
    pub retry_count: Option<u32>,
    pub correlation_id: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    #[serde(default)]
    pub data: BTreeMap<String, serde_json::Value>,
}

static SECRET_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"AIza[0-9A-Za-z\-_]{35}",
        r"sk-[a-zA-Z0-9]{20,}",
        r"ghp_[0-9a-zA-Z]{36}",
        r"(?i)bearer\s+[a-zA-Z0-9._\-]{16,}",
        r"(?i)(cookie|set-cookie|authorization|x-api-key)\s*[:=]\s*[^\s,;]+",
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
    ]
    .iter()
    .filter_map(|pat| Regex::new(pat).ok())
    .collect()
});

/// Formats the current system time as an ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SS.sssZ`).
pub fn utc_timestamp_now() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil-from-days algorithm (Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z")
}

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
    pub no_log: bool,
    seq: u64,
}

impl JsonlTracer {
    pub fn new(trace_dir: &Path, session_id: SessionId, run_id: RunId) -> Result<Self, TraceError> {
        Self::with_options(trace_dir, session_id, run_id, false)
    }

    pub fn with_options(
        trace_dir: &Path,
        session_id: SessionId,
        run_id: RunId,
        no_log: bool,
    ) -> Result<Self, TraceError> {
        let dir = trace_dir.join(session_id.as_str());
        std::fs::create_dir_all(&dir)?;
        let file_path = dir.join(format!("{}.jsonl", run_id.as_str()));
        Ok(Self {
            session_id,
            run_id,
            file_path,
            no_log,
            seq: 0,
        })
    }

    pub fn emit(
        &mut self,
        event_type: TraceEventType,
        data: BTreeMap<String, serde_json::Value>,
    ) -> Result<TraceEvent, TraceError> {
        self.emit_detailed(event_type, TraceDetails::default(), data)
    }

    pub fn emit_detailed(
        &mut self,
        event_type: TraceEventType,
        details: TraceDetails,
        data: BTreeMap<String, serde_json::Value>,
    ) -> Result<TraceEvent, TraceError> {
        self.seq += 1;
        let event = TraceEvent {
            id: format!("{}_{}", self.run_id.as_str(), self.seq),
            timestamp: utc_timestamp_now(),
            session_id: self.session_id.clone(),
            run_id: self.run_id.clone(),
            event_type,
            step_id: details.step_id,
            tool_name: details.tool_name,
            duration_ms: details.duration_ms,
            status: details.status,
            retry_count: details.retry_count,
            correlation_id: details.correlation_id,
            data,
        };
        let is_security_audit = matches!(
            event_type,
            TraceEventType::Permission | TraceEventType::Error | TraceEventType::Escalate
        );
        if self.no_log && !is_security_audit {
            return Ok(event);
        }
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
            assert!(!content.contains("1970-01-01"));
        }
    }

    #[test]
    fn no_log_suppresses_prompt_but_retains_permission_audit() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let tracer =
            JsonlTracer::with_options(tmp.path(), SessionId::from("s2"), RunId::from("r2"), true);
        assert!(tracer.is_ok());
        if let Ok(mut t) = tracer {
            let _ = t.emit(TraceEventType::Prompt, BTreeMap::new());
            assert!(!t.file_path.exists());
            let _ = t.emit_detailed(
                TraceEventType::Permission,
                TraceDetails {
                    step_id: Some(1),
                    tool_name: Some("fs_delete_file".to_owned()),
                    status: Some("denied".to_owned()),
                    ..Default::default()
                },
                BTreeMap::new(),
            );
            let content = std::fs::read_to_string(&t.file_path).unwrap_or_default();
            assert!(content.contains("fs_delete_file"));
            assert!(!content.contains("\"prompt\""));
        }
    }
}
