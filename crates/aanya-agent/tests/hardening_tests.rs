//! Phase 9 hardening tests: malformed input fuzz-smoke, chaos, and soak (`R-P9-03`..`R-P9-07`).

use aanya_agent::{AgentConfig, AgentLoop};
use aanya_config::{LoadConfigOptions, load_config};
use aanya_policy::{PermissionGate, PolicyOptions};
use aanya_provider::ollama::{OllamaConfig, OllamaProvider};
use aanya_provider::repair::{extract_json_object, repair_tool_name};
use aanya_sandbox_core::SafePath;
use aanya_tools::ToolRegistry;
use aanya_types::Message;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[test]
fn fuzz_smoke_parsers_never_panic_on_malformed_inputs() {
    let weird_inputs = [
        "",
        "\0\0\0",
        "{{{",
        "\"unterminated",
        "../etc/passwd",
        "/abs/path",
        "\\\\server\\share",
        &"x".repeat(10_000),
        "```json\n{\"a\": [1, 2,}\n```",
    ];
    let avail = vec!["fs_read_file".to_owned(), "git_status".to_owned()];

    for raw in weird_inputs {
        let _ = extract_json_object(raw);
        let _ = repair_tool_name(raw, &avail);
        let _ = SafePath::parse(raw);
    }

    let Ok(tmp) = tempfile::tempdir() else {
        return;
    };
    let _ = std::fs::write(tmp.path().join("default.toml"), "broken = [[[");
    let res = load_config(&LoadConfigOptions {
        project_dir: Some(tmp.path().to_path_buf()),
        ..Default::default()
    });
    assert!(res.is_err());
}

#[tokio::test]
async fn chaos_provider_unreachable_and_pre_cancelled_loop_fail_gracefully() {
    let Ok(provider) = OllamaProvider::new(OllamaConfig {
        base_url: "http://127.0.0.1:1".to_owned(),
        ..Default::default()
    }) else {
        return;
    };
    let mut agent = AgentLoop::new(
        Arc::new(provider),
        Arc::new(ToolRegistry::new()),
        Arc::new(PermissionGate::new(&PolicyOptions::default())),
        AgentConfig::default(),
    );
    let (tx, _rx) = mpsc::channel(16);
    let mut history = vec![Message::User {
        content: "hi".to_owned(),
        parts: None,
    }];

    // Pre-cancelled token
    let cancel = CancellationToken::new();
    cancel.cancel();
    let res_cancel = agent.run_turn(&mut history, "", &tx, cancel).await;
    assert!(res_cancel.is_err());

    // Unreachable provider
    let res_net = agent
        .run_turn(&mut history, "", &tx, CancellationToken::new())
        .await;
    assert!(res_net.is_err());
}

#[test]
fn soak_context_and_repair_1000_iterations() {
    let avail = vec!["fs_read_file".to_owned(), "fs_write_file".to_owned()];
    for i in 0..1000 {
        let name = if i % 2 == 0 {
            "fs.read_file"
        } else {
            "fs_write_fil"
        };
        assert!(repair_tool_name(name, &avail).is_some());
    }
}
