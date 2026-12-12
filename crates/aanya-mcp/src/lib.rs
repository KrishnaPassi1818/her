//! MCP host/client over stdio, tool-name aliasing, and supervisor (`R-P5-01`).

use serde::{Deserialize, Serialize};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum McpError {
    #[error("MCP I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("MCP JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("MCP protocol error: {0}")]
    Protocol(String),
    #[error("MCP call cancelled")]
    Cancelled,
    #[error("circuit breaker open for MCP server '{0}'")]
    CircuitOpen(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "inputSchema", default)]
    pub input_schema: serde_json::Value,
}

/// Converts `server` + `tool_name` into a model-safe alias matching `^[a-zA-Z0-9_]{1,64}$`.
pub fn sanitize_tool_alias(server: &str, tool_name: &str) -> String {
    let raw = format!("{server}_{tool_name}");
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect()
}

/// Tracks restart attempts and trips a circuit breaker after consecutive failures.
#[derive(Debug, Clone)]
pub struct McpSupervisor {
    pub server_name: String,
    pub max_failures: u32,
    failures: u32,
}

impl McpSupervisor {
    pub fn new(server_name: impl Into<String>, max_failures: u32) -> Self {
        Self {
            server_name: server_name.into(),
            max_failures,
            failures: 0,
        }
    }

    pub fn record_failure(&mut self) -> bool {
        self.failures += 1;
        self.failures < self.max_failures
    }

    pub fn record_success(&mut self) {
        self.failures = 0;
    }

    pub fn is_open(&self) -> bool {
        self.failures >= self.max_failures
    }
}

/// Stdio JSON-RPC 2.0 MCP client.
pub struct McpStdioClient {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: AtomicU64,
}

impl McpStdioClient {
    pub async fn connect(program: &str, args: &[&str]) -> Result<Self, McpError> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| McpError::Protocol("missing child stdin".to_owned()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| McpError::Protocol("missing child stdout".to_owned()))?;

        let mut client = Self {
            _child: child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: AtomicU64::new(1),
        };
        client.initialize().await?;
        Ok(client)
    }

    async fn send_json(&mut self, value: &serde_json::Value) -> Result<(), McpError> {
        let line = serde_json::to_string(value)? + "\n";
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.flush().await?;
        Ok(())
    }

    async fn read_response(&mut self) -> Result<serde_json::Value, McpError> {
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).await?;
        if n == 0 {
            return Err(McpError::Protocol("MCP server closed stdout".to_owned()));
        }
        Ok(serde_json::from_str(&line)?)
    }

    async fn initialize(&mut self) -> Result<(), McpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "aanya-mcp", "version": "0.1.0" }
            }
        }))
        .await?;
        let _resp = self.read_response().await?;
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .await?;
        Ok(())
    }

    pub async fn list_tools(&mut self) -> Result<Vec<McpToolInfo>, McpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/list",
            "params": {}
        }))
        .await?;
        let resp = self.read_response().await?;
        let tools_val = resp
            .get("result")
            .and_then(|r| r.get("tools"))
            .cloned()
            .unwrap_or_else(|| serde_json::json!([]));
        Ok(serde_json::from_value(tools_val)?)
    }

    async fn read_response_for_id(
        &mut self,
        expected_id: u64,
    ) -> Result<serde_json::Value, McpError> {
        loop {
            let val = self.read_response().await?;
            match val.get("id").and_then(serde_json::Value::as_u64) {
                Some(id) if id == expected_id => return Ok(val),
                Some(_) | None => {
                    // Discard stale responses and ignore server notifications while awaiting our id.
                }
            }
        }
    }

    async fn send_cancelled_notification(&mut self, request_id: u64) {
        let _ = self
            .send_json(&serde_json::json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": {
                    "requestId": request_id,
                    "reason": "cancelled by client"
                }
            }))
            .await;
    }

    pub async fn call_tool(
        &mut self,
        name: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, McpError> {
        self.call_tool_cancellable(name, arguments, CancellationToken::new())
            .await
    }

    pub async fn call_tool_cancellable(
        &mut self,
        name: &str,
        arguments: serde_json::Value,
        cancel: CancellationToken,
    ) -> Result<serde_json::Value, McpError> {
        if cancel.is_cancelled() {
            return Err(McpError::Cancelled);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send_json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }))
        .await?;

        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                self.send_cancelled_notification(id).await;
                Err(McpError::Cancelled)
            }
            res = self.read_response_for_id(id) => res,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn aliasing_and_circuit_breaker() {
        assert_eq!(sanitize_tool_alias("fs", "read.file"), "fs_read_file");
        let mut sup = McpSupervisor::new("demo", 2);
        assert!(sup.record_failure());
        assert!(!sup.record_failure());
        assert!(sup.is_open());
        sup.record_success();
        assert!(!sup.is_open());
    }

    #[tokio::test]
    async fn cancelled_call_tool_aborts_promptly_and_sends_notification() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let log_path = tmp.path().join("mcp_in.log");
        let script = format!(
            "while IFS= read -r line; do \
               printf '%s\\n' \"$line\" >> '{}'; \
               case \"$line\" in \
                 *initialize*) printf '{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"capabilities\":{{}}}}}}\\n' ;; \
                 *tools/call*) (sleep 2) & ;; \
               esac; \
             done",
            log_path.display()
        );
        let Ok(mut client) = McpStdioClient::connect("sh", &["-c", &script]).await else {
            return;
        };
        let cancel = CancellationToken::new();
        let cancel_bg = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            cancel_bg.cancel();
        });
        let started = std::time::Instant::now();
        let res = client
            .call_tool_cancellable("slow_op", serde_json::json!({}), cancel)
            .await;
        assert!(matches!(res, Err(McpError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(2));
        tokio::time::sleep(Duration::from_millis(40)).await;
        let logged = std::fs::read_to_string(&log_path).unwrap_or_default();
        assert!(
            logged.contains("notifications/cancelled"),
            "expected notifications/cancelled in log: {logged}"
        );
    }
}
