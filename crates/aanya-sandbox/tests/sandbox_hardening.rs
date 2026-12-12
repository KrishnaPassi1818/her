use aanya_sandbox_core::{SandboxError, SandboxProfile, run_sandboxed};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

fn proc_exists(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

#[tokio::test]
async fn timeout_kills_process_group() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let pid_file = tmp.path().join("child.pid");
    let script = format!("sleep 300 & echo $! > '{}' ; sleep 300", pid_file.display());
    let profile = SandboxProfile {
        timeout_ms: 300,
        ..Default::default()
    };
    let res = run_sandboxed("bash", &["-c", &script], tmp.path(), &profile).await;
    assert!(
        matches!(res, Err(SandboxError::Timeout(_))),
        "expected Timeout, got {res:?}"
    );

    tokio::time::sleep(Duration::from_millis(150)).await;
    let raw = std::fs::read_to_string(&pid_file)?;
    let child_pid: u32 = raw.trim().parse()?;
    assert!(
        !proc_exists(child_pid),
        "orphan background child PID {child_pid} survived process-group kill!"
    );
    Ok(())
}

#[tokio::test]
async fn kill_on_drop_terminates_spawned_group() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let pid_file = tmp.path().join("drop_child.pid");
    let script = format!("sleep 300 & echo $! > '{}' ; sleep 300", pid_file.display());
    let profile = SandboxProfile {
        timeout_ms: 30_000,
        ..Default::default()
    };
    let tmp_path = tmp.path().to_path_buf();
    let handle = tokio::spawn(async move {
        let _ = run_sandboxed("bash", &["-c", &script], &tmp_path, &profile).await;
    });

    // Wait for child.pid to appear
    for _ in 0..40 {
        if pid_file.exists()
            && !std::fs::read_to_string(&pid_file)
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let child_pid: u32 = std::fs::read_to_string(&pid_file)?.trim().parse()?;
    handle.abort();
    let _ = handle.await;
    tokio::time::sleep(Duration::from_millis(150)).await;

    // Clean up if test fails before asserting
    if proc_exists(child_pid) {
        let _ = Command::new("kill")
            .args(["-KILL", &child_pid.to_string()])
            .status();
    }
    assert!(
        !proc_exists(child_pid),
        "child PID {child_pid} survived task abort / kill_on_drop!"
    );
    Ok(())
}

#[tokio::test]
async fn output_cap_truncates_large_stdout_and_stderr() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let profile = SandboxProfile {
        timeout_ms: 10_000,
        max_output_bytes: 1024,
        ..Default::default()
    };
    let out = run_sandboxed(
        "python3",
        &[
            "-c",
            "import sys; sys.stdout.write('A'*5000); sys.stderr.write('B'*5000)",
        ],
        tmp.path(),
        &profile,
    )
    .await?;
    assert!(out.truncated, "expected truncated=true");
    assert!(out.stdout.len() <= 1024);
    assert!(out.stderr.len() <= 1024);
    assert!(out.stdout_bytes >= 5000);
    assert!(out.stderr_bytes >= 5000);
    Ok(())
}

#[tokio::test]
async fn cwd_outside_roots_and_symlink_escape_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let ws = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    let profile = SandboxProfile {
        allowed_roots: vec![ws.path().to_path_buf()],
        ..Default::default()
    };
    let res = run_sandboxed("sh", &["-c", "pwd"], outside.path(), &profile).await;
    assert!(
        matches!(res, Err(SandboxError::CwdOutsideRoots(_))),
        "expected CwdOutsideRoots, got {res:?}"
    );

    #[cfg(unix)]
    {
        let link = ws.path().join("cwd_escape");
        std::os::unix::fs::symlink(outside.path(), &link)?;
        let sym_res = run_sandboxed("sh", &["-c", "pwd"], &link, &profile).await;
        assert!(
            matches!(sym_res, Err(SandboxError::CwdOutsideRoots(_))),
            "expected CwdOutsideRoots for symlink, got {sym_res:?}"
        );
    }
    Ok(())
}
