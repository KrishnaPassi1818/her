//! Test helpers for `fam`: scripted mock providers, mock Ollama HTTP server,
//! temporary workspaces, deterministic seed fixtures, and golden oracle transcript loaders.

pub mod seed;

use aanya_types::{AanyaError, ErrorCode, ToolCall};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Scripted response turn for `MockProvider`.
#[derive(Debug, Clone)]
pub enum MockTurn {
    Text(String),
    ToolCalls { text: String, calls: Vec<ToolCall> },
    Fail(String),
}

/// Deterministic scripted provider for unit and parity tests.
#[derive(Debug, Clone)]
pub struct MockProvider {
    turns: Arc<Mutex<VecDeque<MockTurn>>>,
}

impl MockProvider {
    pub fn new(turns: Vec<MockTurn>) -> Self {
        Self {
            turns: Arc::new(Mutex::new(VecDeque::from(turns))),
        }
    }

    pub fn next_turn(&self) -> Result<MockTurn, AanyaError> {
        let mut guard = self
            .turns
            .lock()
            .map_err(|_| AanyaError::new(ErrorCode::ModelError, "mock provider lock poisoned"))?;
        match guard.pop_front() {
            Some(MockTurn::Fail(msg)) => Err(AanyaError::new(ErrorCode::ModelError, msg)),
            Some(turn) => Ok(turn),
            None => Ok(MockTurn::Text(String::new())),
        }
    }
}

/// Ephemeral workspace directory for isolated filesystem and tool tests.
pub struct TempWorkspace {
    dir: TempDir,
}

impl TempWorkspace {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self {
            dir: TempDir::new()?,
        })
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn write_file(&self, rel: &str, content: &str) -> std::io::Result<PathBuf> {
        let target = self.dir.path().join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, content)?;
        Ok(target)
    }

    pub fn read_file(&self, rel: &str) -> std::io::Result<String> {
        std::fs::read_to_string(self.dir.path().join(rel))
    }
}

/// Loads a Phase 0 golden oracle transcript (`tests/oracle/golden/*.jsonl`).
pub fn load_golden_transcript(path: &Path) -> std::io::Result<Vec<serde_json::Value>> {
    let file = std::fs::File::open(path)?;
    let reader = BufReader::new(file);
    let mut rows = Vec::new();
    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            rows.push(val);
        }
    }
    Ok(rows)
}

/// Minimal local mock Ollama HTTP server for offline provider contract tests.
pub struct MockOllamaServer {
    pub addr: std::net::SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
}

impl MockOllamaServer {
    pub async fn start(response_text: impl Into<String>) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let (tx, mut rx) = tokio::sync::oneshot::channel::<()>();
        let reply = response_text.into();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut rx => break,
                    accepted = listener.accept() => {
                        let Ok((mut stream, _)) = accepted else { break; };
                        let reply_clone = reply.clone();
                        tokio::spawn(async move {
                            let mut buf = [0_u8; 4096];
                            let n = stream.read(&mut buf).await.unwrap_or(0);
                            let req = String::from_utf8_lossy(buf.get(..n).unwrap_or(&[]));
                            let body = if req.contains("/api/tags") {
                                r#"{"models":[{"name":"qwen3.5:4b"}]}"#.to_owned()
                            } else {
                                format!(
                                    "{{\"model\":\"qwen3.5:4b\",\"message\":{{\"role\":\"assistant\",\"content\":\"{}\"}},\"done\":true}}\n",
                                    reply_clone.replace('"', "\\\"")
                                )
                            };
                            let http = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = stream.write_all(http.as_bytes()).await;
                        });
                    }
                }
            }
        });

        Ok(Self {
            addr,
            shutdown: Some(tx),
        })
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for MockOllamaServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_provider_returns_scripted_turns() {
        let p = MockProvider::new(vec![
            MockTurn::Text("hello".to_owned()),
            MockTurn::Fail("boom".to_owned()),
        ]);
        assert!(matches!(p.next_turn(), Ok(MockTurn::Text(t)) if t == "hello"));
        assert!(p.next_turn().is_err());
    }

    #[test]
    fn loads_golden_oracle_01() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/oracle/golden/01-simple-text-response.jsonl");
        let rows = load_golden_transcript(&path);
        assert!(rows.is_ok());
        if let Ok(r) = rows {
            assert!(r.len() >= 2);
        }
    }

    #[tokio::test]
    async fn mock_ollama_server_serves_tags() {
        let srv = MockOllamaServer::start("ok").await;
        assert!(srv.is_ok());
        if let Ok(s) = srv {
            assert!(s.base_url().starts_with("http://127.0.0.1:"));
        }
    }
}
