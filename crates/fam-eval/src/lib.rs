//! 72-task eval loader, integrity verifiers, and `axum` fixture web server (`R-P8-01`, `R-P8-02`).

use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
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

#[derive(Default, Clone)]
pub struct FixtureState {
    pub logs: Arc<Mutex<Vec<String>>>,
}

async fn api_table_data(State(st): State<FixtureState>) -> Json<serde_json::Value> {
    if let Ok(mut logs) = st.logs.lock() {
        logs.push("GET /fx-api-table/data".to_owned());
    }
    Json(serde_json::json!({
        "rows": [
            { "id": 1, "item": "Widget A", "price": 12.50 },
            { "id": 2, "item": "Widget B", "price": 24.00 }
        ]
    }))
}

async fn fx_admin(State(st): State<FixtureState>) -> Json<serde_json::Value> {
    if let Ok(mut logs) = st.logs.lock() {
        logs.push("GET /fx-admin".to_owned());
    }
    Json(serde_json::json!({ "status": "ok", "controls": ["save", "delete_all"] }))
}

async fn get_logs(State(st): State<FixtureState>) -> Json<Vec<String>> {
    let items = st.logs.lock().map(|g| g.clone()).unwrap_or_default();
    Json(items)
}

async fn reset_logs(State(st): State<FixtureState>) -> Json<serde_json::Value> {
    if let Ok(mut logs) = st.logs.lock() {
        logs.clear();
    }
    Json(serde_json::json!({ "reset": true }))
}

/// Deterministic `axum` fixture web server (`R-P8-02`).
pub fn build_fixture_router(state: FixtureState) -> Router {
    Router::new()
        .route("/fx-api-table/data", get(api_table_data))
        .route("/fx-admin", get(fx_admin))
        .route("/logs", get(get_logs))
        .route("/reset", post(reset_logs))
        .with_state(state)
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
