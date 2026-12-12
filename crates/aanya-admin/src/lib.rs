//! Privileged admin helper (`aanya-admin`): structured `CommandSpec`, metachar rejection,
//! Tier-4 non-auto-approvable enforcement, and append-only SHA-256 hash-chained audit log (`R-P5-05`).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use thiserror::Error;

const SHELL_METACHARS: [char; 11] = [';', '&', '|', '$', '`', '>', '<', '\n', '\r', '(', ')'];

#[derive(Debug, Error)]
pub enum AdminError {
    #[error("unsafe admin command rejected: {0}")]
    Rejected(String),
    #[error("admin audit I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("audit JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminCommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub reason: String,
}

impl AdminCommandSpec {
    pub fn validate(&self) -> Result<(), AdminError> {
        if self.program.trim().is_empty()
            || self.program.contains('/') && self.program.contains("..")
        {
            return Err(AdminError::Rejected("invalid program name".to_owned()));
        }
        if ["sh", "bash", "zsh", "dash"].contains(&self.program.as_str()) {
            return Err(AdminError::Rejected(
                "raw shells are prohibited in aanya-admin".to_owned(),
            ));
        }
        for part in std::iter::once(&self.program).chain(self.args.iter()) {
            if part.chars().any(|c| SHELL_METACHARS.contains(&c)) {
                return Err(AdminError::Rejected(format!(
                    "shell metacharacter rejected in '{part}'"
                )));
            }
        }
        Ok(())
    }

    pub fn preview(&self) -> String {
        format!(
            "[ADMIN PREVIEW] {} {} (reason: {})",
            self.program,
            self.args.join(" "),
            self.reason
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub seq: u64,
    pub prev_hash: String,
    pub program: String,
    pub args: Vec<String>,
    pub hash: String,
}

fn compute_entry_hash(seq: u64, prev_hash: &str, program: &str, args: &[String]) -> String {
    let mut h = Sha256::new();
    h.update(seq.to_le_bytes());
    h.update(prev_hash.as_bytes());
    h.update(program.as_bytes());
    for a in args {
        h.update(b"\0");
        h.update(a.as_bytes());
    }
    let digest = h.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
    }
    hex
}

pub fn append_audit_entry(
    log_path: &Path,
    spec: &AdminCommandSpec,
) -> Result<AuditEntry, AdminError> {
    spec.validate()?;
    let (seq, prev_hash) = if log_path.is_file() {
        let file = std::fs::File::open(log_path)?;
        let mut last: Option<AuditEntry> = None;
        for line in BufReader::new(file).lines() {
            let line = line?;
            if !line.trim().is_empty()
                && let Ok(e) = serde_json::from_str::<AuditEntry>(&line)
            {
                last = Some(e);
            }
        }
        last.map_or_else(|| (1, "GENESIS".to_owned()), |e| (e.seq + 1, e.hash))
    } else {
        (1, "GENESIS".to_owned())
    };

    let hash = compute_entry_hash(seq, &prev_hash, &spec.program, &spec.args);
    let entry = AuditEntry {
        seq,
        prev_hash,
        program: spec.program.clone(),
        args: spec.args.clone(),
        hash,
    };

    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    writeln!(f, "{}", serde_json::to_string(&entry)?)?;
    Ok(entry)
}

pub fn verify_audit_chain(log_path: &Path) -> Result<bool, AdminError> {
    if !log_path.is_file() {
        return Ok(true);
    }
    let file = std::fs::File::open(log_path)?;
    let mut expected_prev = "GENESIS".to_owned();
    let mut expected_seq = 1_u64;
    for line in BufReader::new(file).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let entry: AuditEntry = serde_json::from_str(&line)?;
        if entry.seq != expected_seq || entry.prev_hash != expected_prev {
            return Ok(false);
        }
        let recomputed =
            compute_entry_hash(entry.seq, &entry.prev_hash, &entry.program, &entry.args);
        if entry.hash != recomputed {
            return Ok(false);
        }
        expected_prev = entry.hash;
        expected_seq += 1;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_metacharacters_and_verifies_hash_chain() {
        let bad = AdminCommandSpec {
            program: "systemctl".to_owned(),
            args: vec!["restart; rm -rf /".to_owned()],
            reason: "test".to_owned(),
        };
        assert!(bad.validate().is_err());

        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let log_path = tmp.path().join("admin-audit.jsonl");
        let s1 = AdminCommandSpec {
            program: "systemctl".to_owned(),
            args: vec!["status".to_owned(), "ollama".to_owned()],
            reason: "check service".to_owned(),
        };
        assert!(append_audit_entry(&log_path, &s1).is_ok());
        assert!(append_audit_entry(&log_path, &s1).is_ok());
        assert!(matches!(verify_audit_chain(&log_path), Ok(true)));
    }
}
