use aanya_testkit::MockOllamaServer;
use std::path::PathBuf;
use std::process::Command;

fn fam_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_aanya"))
}

fn legacy_fam_shim_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fam"))
}

#[test]
fn cli_doctor_json_and_config_show() {
    let doc = Command::new(fam_bin()).args(["doctor", "--json"]).output();
    assert!(doc.is_ok());
    if let Ok(out) = doc {
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("OS"));
    }

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = Command::new(fam_bin())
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
    let out = tokio::process::Command::new(fam_bin())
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
        let out = Command::new(fam_bin())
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

        let doc = Command::new(fam_bin())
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
    let tools_out = Command::new(fam_bin())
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
        let out = tokio::process::Command::new(fam_bin())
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
            !home.path().join(".aanya/traces").exists()
                || std::fs::read_dir(home.path().join(".aanya/traces"))
                    .map(
                        |mut d| d.all(|e| e.ok().is_none_or(|x| std::fs::read_dir(x.path())
                            .map(|mut c| c.next().is_none())
                            .unwrap_or(true)))
                    )
                    .unwrap_or(true),
            "--no-log should suppress general prompt/session trace files"
        );
    }

    let shim = Command::new(legacy_fam_shim_bin())
        .args(["tools", "list", "--json"])
        .output();
    assert!(matches!(shim, Ok(ref o) if o.status.success()));

    for sh in ["bash", "zsh", "fish"] {
        let comp = Command::new(fam_bin()).args(["completions", sh]).output();
        assert!(matches!(comp, Ok(ref o) if o.status.success()));
        if let Ok(o) = comp {
            let txt = String::from_utf8_lossy(&o.stdout);
            assert!(txt.contains("aanya"));
        }
    }
}
