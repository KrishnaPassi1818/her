use aanya_sandbox::tools::{execute_run_command, execute_terminate_process, register_tracked_pid};
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use tokio::sync::Mutex;

static CWD_LOCK: Mutex<()> = Mutex::const_new(());

struct CwdGuard(PathBuf);

impl Drop for CwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

#[tokio::test]
async fn mcp_server_env_scrub_hides_api_keys_and_tokens() -> Result<(), Box<dyn std::error::Error>>
{
    let ws = tempfile::tempdir()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_aanya-sandbox"))
        .current_dir(ws.path())
        .env("FAKE_API_KEY", "x_secret_key")
        .env("GEMINI_API_KEY", "AIzaFakeKey")
        .env("MISTRAL_API_KEY", "mistral_secret")
        .env("MY_SECRET_TOKEN", "tok_123")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;

    let mut stdin = child.stdin.take().ok_or("missing stdin")?;
    let stdout = child.stdout.take().ok_or("missing stdout")?;
    let mut reader = BufReader::new(stdout);

    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})
    )?;
    let mut line = String::new();
    reader.read_line(&mut line)?;

    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"run_command","arguments":{"command":"env"}}})
    )?;
    line.clear();
    reader.read_line(&mut line)?;
    drop(stdin);
    let _ = child.wait();

    let resp: serde_json::Value = serde_json::from_str(&line)?;
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .ok_or("missing tool output text")?;
    let parsed: serde_json::Value = serde_json::from_str(text)?;
    let env_out = parsed["stdout"].as_str().unwrap_or("");
    assert!(
        !env_out.contains("FAKE_API_KEY"),
        "FAKE_API_KEY leaked: {env_out}"
    );
    assert!(!env_out.contains("GEMINI_API_KEY"), "GEMINI_API_KEY leaked");
    assert!(
        !env_out.contains("MISTRAL_API_KEY"),
        "MISTRAL_API_KEY leaked"
    );
    assert!(
        !env_out.contains("MY_SECRET_TOKEN"),
        "MY_SECRET_TOKEN leaked"
    );
    assert!(
        parsed.get("sandbox_mode").is_some(),
        "expected sandbox_mode in result: {parsed}"
    );
    Ok(())
}

#[tokio::test]
async fn server_rejects_cwd_outside_roots_and_symlink_escape(
) -> Result<(), Box<dyn std::error::Error>> {
    let _cwd_lock = CWD_LOCK.lock().await;
    let orig = std::env::current_dir()?;
    let _guard = CwdGuard(orig);
    let ws = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    std::env::set_current_dir(ws.path())?;

    let outside_res = execute_run_command(json!({
        "command": "pwd",
        "cwd": outside.path().to_string_lossy()
    }))
    .await;
    assert_eq!(
        outside_res.is_error,
        Some(true),
        "expected cwd outside workspace to be rejected"
    );

    #[cfg(unix)]
    {
        let link = ws.path().join("cwd_escape");
        std::os::unix::fs::symlink(outside.path(), &link)?;
        let sym_res = execute_run_command(json!({
            "command": "pwd",
            "cwd": "cwd_escape"
        }))
        .await;
        assert_eq!(
            sym_res.is_error,
            Some(true),
            "expected symlink cwd escape to be rejected"
        );
    }
    Ok(())
}

#[tokio::test]
async fn server_caps_large_stdout_and_reports_truncated() -> Result<(), Box<dyn std::error::Error>>
{
    let _cwd_lock = CWD_LOCK.lock().await;
    let orig = std::env::current_dir()?;
    let _guard = CwdGuard(orig);
    let ws = tempfile::tempdir()?;
    std::env::set_current_dir(ws.path())?;

    let res = execute_run_command(json!({
        "command": "python3 -c \"print('X' * 350000)\"",
        "cwd": ws.path().to_string_lossy()
    }))
    .await;
    assert_eq!(
        res.is_error,
        Some(false),
        "unexpected err: {:?}",
        res.content
    );
    let parsed: serde_json::Value = serde_json::from_str(&res.content[0].text)?;
    assert_eq!(parsed["truncated"], json!(true), "expected truncated=true");
    let stdout = parsed["stdout"].as_str().unwrap_or("");
    assert!(
        stdout.len() <= 256 * 1024,
        "stdout exceeded 256KB cap: {}",
        stdout.len()
    );
    Ok(())
}

#[tokio::test]
async fn server_terminate_only_own_children() -> Result<(), Box<dyn std::error::Error>> {
    let self_pid = std::process::id();
    let res = execute_terminate_process(json!({
        "pid": self_pid,
        "signal": "SIGTERM"
    }))
    .await;
    assert_eq!(
        res.is_error,
        Some(true),
        "terminate_process must refuse self PID"
    );

    let untracked = execute_terminate_process(json!({
        "pid": 999_999_u32,
        "signal": "SIGTERM"
    }))
    .await;
    assert_eq!(
        untracked.is_error,
        Some(true),
        "terminate_process must refuse untracked PID"
    );

    let mut child = Command::new("sleep").arg("30").spawn()?;
    let cpid = child.id();
    register_tracked_pid(cpid);
    let tracked = execute_terminate_process(json!({
        "pid": cpid,
        "signal": "SIGKILL"
    }))
    .await;
    assert_eq!(
        tracked.is_error,
        Some(false),
        "terminate_process should terminate tracked child PID: {:?}",
        tracked.content
    );
    let _ = child.wait();
    Ok(())
}
