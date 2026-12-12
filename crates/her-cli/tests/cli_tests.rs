use her_testkit::MockOllamaServer;
use std::path::PathBuf;
use std::process::Command;

fn her_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_her"))
}

fn legacy_aanya_shim_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aanya"))
}

#[test]
fn cli_doctor_json_and_config_show() {
    let doc = Command::new(her_bin()).args(["doctor", "--json"]).output();
    assert!(doc.is_ok());
    if let Ok(out) = doc {
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("OS"));
    }

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = Command::new(her_bin())
        .current_dir(root)
        .args(["config", "show", "--effective"])
        .output();
    assert!(cfg.is_ok());
    if let Ok(out) = cfg {
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("ollama:qwen3.5:4b"));
    }
}

#[tokio::test]
async fn cli_headless_print_against_mock_ollama() {
    let Ok(srv) = MockOllamaServer::start("Headless Rust OK").await else {
        return;
    };
    let out = tokio::process::Command::new(her_bin())
        .args([
            "-p",
            "say hi",
            "--output-format",
            "json",
            "--ollama-url",
            &srv.base_url(),
        ])
        .output()
        .await;
    assert!(out.is_ok());
    if let Ok(o) = out {
        assert!(o.status.success());
        let stdout = String::from_utf8_lossy(&o.stdout);
        assert!(stdout.contains("Headless Rust OK"));
    }
}

#[test]
fn cli_clean_env_no_node_dependency() {
    let tmp_dir = tempfile::tempdir().ok();
    let tmp_home = tempfile::tempdir().ok();
    assert!(tmp_dir.is_some() && tmp_home.is_some());
    if let (Some(dir), Some(home)) = (tmp_dir, tmp_home) {
        let out = Command::new(her_bin())
            .current_dir(dir.path())
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .args(["config", "show", "--effective"])
            .output();
        assert!(out.is_ok());
        if let Ok(o) = out {
            assert!(o.status.success());
            let stdout = String::from_utf8_lossy(&o.stdout);
            assert!(stdout.contains("ollama:qwen3.5:4b"));
            assert!(!stdout.contains("\"command\": \"node\""));
        }

        let doc = Command::new(her_bin())
            .current_dir(dir.path())
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .args(["doctor", "--json"])
            .output();
        assert!(doc.is_ok());
        if let Ok(o) = doc {
            assert!(o.status.success());
            let stdout = String::from_utf8_lossy(&o.stdout);
            assert!(stdout.contains("\"Config\""));
            assert!(stdout.contains("\"Ollama\""));
            assert!(stdout.contains("\"ANARC\""));
        }
    }
}

#[tokio::test]
async fn cli_positional_prompt_verbose_quiet_and_tools_list() {
    let tools_out = Command::new(her_bin())
        .args(["tools", "list", "--json"])
        .output();
    assert!(tools_out.is_ok());
    if let Ok(o) = tools_out {
        assert!(o.status.success());
        let stdout = String::from_utf8_lossy(&o.stdout);
        assert!(stdout.contains("fs_read_file"));
        assert!(stdout.contains("fs_undo"));
    }

    let Ok(srv) = MockOllamaServer::start("Positional Rust OK").await else {
        return;
    };
    let tmp_home = tempfile::tempdir().ok();
    assert!(tmp_home.is_some());
    if let Some(home) = tmp_home {
        let out = tokio::process::Command::new(her_bin())
            .env("HOME", home.path())
            .args([
                "say hi cleanly",
                "--verbose",
                "--no-log",
                "--ollama-url",
                &srv.base_url(),
            ])
            .output()
            .await;
        assert!(out.is_ok());
        if let Ok(o) = out {
            assert!(o.status.success());
            let stdout = String::from_utf8_lossy(&o.stdout);
            assert!(stdout.contains("Goal: say hi cleanly"));
            assert!(stdout.contains("Positional Rust OK"));
        }
        assert!(
            !home.path().join(".her/traces").exists()
                || std::fs::read_dir(home.path().join(".her/traces"))
                    .map(
                        |mut d| d.all(|e| e.ok().is_none_or(|x| std::fs::read_dir(x.path())
                            .map(|mut c| c.next().is_none())
                            .unwrap_or(true)))
                    )
                    .unwrap_or(true),
            "--no-log should suppress general prompt/session trace files"
        );
    }

    let shim = Command::new(legacy_aanya_shim_bin())
        .args(["tools", "list", "--json"])
        .output();
    assert!(matches!(shim, Ok(ref o) if o.status.success()));

    for sh in ["bash", "zsh", "fish"] {
        let comp = Command::new(her_bin()).args(["completions", sh]).output();
        assert!(matches!(comp, Ok(ref o) if o.status.success()));
        if let Ok(o) = comp {
            let txt = String::from_utf8_lossy(&o.stdout);
            assert!(txt.contains("her"));
            assert!(!txt.contains("aanya"));
        }
    }

    // Verify `her migrate` auto-detects and safely migrates ~/.aanya and XDG dirs
    let mig_home = tempfile::tempdir().ok();
    assert!(mig_home.is_some());
    if let Some(mh) = mig_home {
        let aanya_dir = mh.path().join(".aanya");
        let cfg_aanya = mh.path().join(".config/aanya");
        assert!(std::fs::create_dir_all(&aanya_dir).is_ok());
        assert!(std::fs::create_dir_all(&cfg_aanya).is_ok());
        assert!(
            std::fs::write(aanya_dir.join("default.toml"), "[general]\nmaxSteps = 42\n").is_ok()
        );
        assert!(
            std::fs::write(
                cfg_aanya.join("policy.toml"),
                "[policy]\nallow = [\"workspace/**\"]\n"
            )
            .is_ok()
        );

        let mig_out = Command::new(her_bin())
            .env("HOME", mh.path())
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CACHE_HOME")
            .args(["migrate"])
            .output();
        assert!(matches!(mig_out, Ok(ref o) if o.status.success()));
        assert!(mh.path().join(".her/default.toml").is_file());
        assert!(mh.path().join(".config/her/policy.toml").is_file());
        assert!(
            mh.path()
                .join(".aanya/backup-pre-her/default.toml")
                .is_file()
        );
    }
}

#[tokio::test]
async fn cli_tui_backend_ndjson_roundtrip() {
    use her_tui::protocol::{FromTuiMessage, ToTuiMessage};
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let Ok(srv) = MockOllamaServer::start("TUI Backend Rust OK").await else {
        return;
    };
    let tmp_home = tempfile::tempdir().ok();
    assert!(tmp_home.is_some());
    let Some(home) = tmp_home else {
        return;
    };

    let child_res = tokio::process::Command::new(her_bin())
        .env("HOME", home.path())
        .args(["--ollama-url", &srv.base_url(), "--no-log", "tui-backend"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    assert!(child_res.is_ok());
    let Ok(mut child) = child_res else {
        return;
    };

    let Some(mut stdin) = child.stdin.take() else {
        return;
    };
    let Some(stdout) = child.stdout.take() else {
        return;
    };
    let mut lines = BufReader::new(stdout).lines();

    let init_line =
        tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line()).await;
    assert!(matches!(init_line, Ok(Ok(Some(_)))));
    if let Ok(Ok(Some(line))) = init_line {
        let msg: Result<ToTuiMessage, _> = serde_json::from_str(&line);
        assert!(matches!(msg, Ok(ToTuiMessage::Init { .. })), "got: {line}");
    }

    // 1. /help slash command
    let help_cmd = serde_json::to_string(&FromTuiMessage::UserInput {
        text: "/help".to_owned(),
    })
    .unwrap_or_default();
    assert!(
        stdin
            .write_all(format!("{help_cmd}\n").as_bytes())
            .await
            .is_ok()
    );
    assert!(stdin.flush().await.is_ok());

    let mut saw_help_user = false;
    let mut saw_help_finish = false;
    while let Ok(Ok(Some(line))) =
        tokio::time::timeout(std::time::Duration::from_secs(5), lines.next_line()).await
    {
        let parsed: Result<ToTuiMessage, _> = serde_json::from_str(&line);
        assert!(parsed.is_ok(), "invalid ToTuiMessage JSON: {line}");
        match parsed {
            Ok(ToTuiMessage::Message { role, content, .. }) if role == "user" => {
                assert_eq!(content, "/help");
                saw_help_user = true;
            }
            Ok(ToTuiMessage::Finish { response, .. }) => {
                assert!(response.contains("Available commands:"));
                saw_help_finish = true;
                break;
            }
            _ => {}
        }
    }
    assert!(saw_help_user && saw_help_finish);

    // 2. Real prompt routed through MockOllamaServer
    let ask_cmd = serde_json::to_string(&FromTuiMessage::UserInput {
        text: "What is 2+2?".to_owned(),
    })
    .unwrap_or_default();
    assert!(
        stdin
            .write_all(format!("{ask_cmd}\n").as_bytes())
            .await
            .is_ok()
    );
    assert!(stdin.flush().await.is_ok());

    let mut saw_user_msg = false;
    let mut saw_chunk = false;
    let mut saw_finish = false;
    let mut saw_error: Option<String> = None;
    while let Ok(Ok(Some(line))) =
        tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line()).await
    {
        let parsed: Result<ToTuiMessage, _> = serde_json::from_str(&line);
        assert!(parsed.is_ok(), "invalid ToTuiMessage JSON: {line}");
        match parsed {
            Ok(ToTuiMessage::Message { role, content, .. }) if role == "user" => {
                assert_eq!(content, "What is 2+2?");
                saw_user_msg = true;
            }
            Ok(ToTuiMessage::Chunk { delta, .. }) if !delta.is_empty() => {
                saw_chunk = true;
            }
            Ok(ToTuiMessage::Finish { response, .. }) => {
                assert_eq!(response, "TUI Backend Rust OK");
                saw_finish = true;
                break;
            }
            Ok(ToTuiMessage::Error { message }) => {
                saw_error = Some(message);
                break;
            }
            _ => {}
        }
    }
    assert!(
        saw_error.is_none(),
        "unexpected backend error: {saw_error:?}"
    );
    assert!(saw_user_msg && saw_chunk && saw_finish);

    // 3. /clear resets conversation
    let clear_cmd = serde_json::to_string(&FromTuiMessage::UserInput {
        text: "/clear".to_owned(),
    })
    .unwrap_or_default();
    assert!(
        stdin
            .write_all(format!("{clear_cmd}\n").as_bytes())
            .await
            .is_ok()
    );
    assert!(stdin.flush().await.is_ok());

    let mut saw_clear = false;
    while let Ok(Ok(Some(line))) =
        tokio::time::timeout(std::time::Duration::from_secs(5), lines.next_line()).await
    {
        if let Ok(ToTuiMessage::Clear) = serde_json::from_str::<ToTuiMessage>(&line) {
            saw_clear = true;
            break;
        }
    }
    assert!(saw_clear);

    // 4. Exit closes backend cleanly
    let exit_cmd = serde_json::to_string(&FromTuiMessage::Exit).unwrap_or_default();
    assert!(
        stdin
            .write_all(format!("{exit_cmd}\n").as_bytes())
            .await
            .is_ok()
    );
    assert!(stdin.flush().await.is_ok());

    let mut saw_exit = false;
    while let Ok(Ok(Some(line))) =
        tokio::time::timeout(std::time::Duration::from_secs(5), lines.next_line()).await
    {
        if let Ok(ToTuiMessage::Exit) = serde_json::from_str::<ToTuiMessage>(&line) {
            saw_exit = true;
            break;
        }
    }
    assert!(saw_exit);

    let status = tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await;
    assert!(matches!(status, Ok(Ok(s)) if s.success()));
}
