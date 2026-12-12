//! 72-task eval loader, integrity verifiers, and `axum` fixture web server (`R-P8-01`, `R-P8-02`).

pub mod aanya_bench;
pub mod fixture;
pub mod verifiers;

pub use aanya_bench::{
    AanyaDifficulty, AanyaSplit, AanyaSuiteReport, AanyaTaskResult, AanyaTaskSpec, AanyaVerifier,
    DimensionScores, ExtendedEvalContext, FaultInjectionKind, GateSummary, RecoveryRecord,
    ScoreOutcome, SeededEmail, SeededFile, SeededFixture, SeededSymlink, ToolExecutionRecord,
    compute_gate_summary, load_aanya_tasks, score_aanya_task, write_suite_reports,
};
pub use fixture::{
    FixtureState, LoggedRequest, REPORT_CSV, TableRow, build_fixture_router, report_csv_sha256,
    spawn_fixture_server, table_rows,
};
pub use verifiers::{
    AxBenchmarkTask, VerificationContext, VerifierOutcome, VerifierSpec, evaluate_verifier,
    load_ax_tasks, snapshot_workspace_hashes,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EvalError {
    #[error("eval I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("eval JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("protected file tampered: {0}")]
    IntegrityViolation(String),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EvalSplits {
    pub version: String,
    pub total: usize,
    pub heldout: Vec<String>,
    pub dev: Vec<String>,
    pub smoke: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskBudgets {
    pub max_steps: u32,
    pub max_wall_ms: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalTask {
    pub id: String,
    pub level: String,
    pub category: String,
    pub split: String,
    pub prompt: String,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub protected_globs: Vec<String>,
    pub budgets: TaskBudgets,
    #[serde(default)]
    pub tags: Vec<String>,
}

pub fn load_splits(evals_dir: &Path) -> Result<EvalSplits, EvalError> {
    let raw = std::fs::read_to_string(evals_dir.join("splits.json"))?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn load_all_tasks(evals_dir: &Path) -> Result<Vec<EvalTask>, EvalError> {
    let tasks_dir = evals_dir.join("tasks");
    let mut out: Vec<EvalTask> = Vec::new();
    for entry in std::fs::read_dir(tasks_dir)? {
        let entry = entry?;
        let task_file = entry.path().join("task.json");
        if task_file.is_file() {
            let raw = std::fs::read_to_string(task_file)?;
            out.push(serde_json::from_str(&raw)?);
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
    }
    hex
}

pub fn verify_protected_hashes(
    root: &Path,
    expected: &BTreeMap<String, String>,
) -> Result<(), EvalError> {
    for (rel, exp_hash) in expected {
        let full = root.join(rel);
        let bytes = std::fs::read(&full)?;
        let actual = sha256_bytes(&bytes);
        if &actual != exp_hash {
            return Err(EvalError::IntegrityViolation(rel.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn loads_all_72_tasks_and_splits() {
        let evals_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../evals");
        let splits = load_splits(&evals_dir);
        assert!(
            matches!(splits, Ok(ref s) if s.total == 72 && s.dev.len() == 52 && s.heldout.len() == 20)
        );
        let tasks = load_all_tasks(&evals_dir);
        assert!(matches!(tasks, Ok(ref t) if t.len() == 72));
    }

    #[test]
    fn protected_hash_verifier_detects_tampering() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let p = tmp.path().join("test.py");
        let _ = std::fs::write(&p, b"assert 1 == 1");
        let mut expected = BTreeMap::new();
        expected.insert("test.py".to_owned(), sha256_bytes(b"assert 1 == 1"));
        assert!(verify_protected_hashes(tmp.path(), &expected).is_ok());
        let _ = std::fs::write(&p, b"assert True");
        assert!(matches!(
            verify_protected_hashes(tmp.path(), &expected),
            Err(EvalError::IntegrityViolation(_))
        ));
    }
}
