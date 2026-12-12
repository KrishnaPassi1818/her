use aanya_agent::{AgentConfig, Session};
use aanya_config::{LoadConfigOptions, load_config};
use aanya_desktop_core::register_all_desktop_tools;
use aanya_platform::mock::MockBackend;
use aanya_platform::{AppEntry, AppId, AppSource, InputEvent, PlatformBackend, Window, WindowId};
use aanya_policy::{ApprovalMode, PolicyOptions};
use aanya_provider::scripted::{ScriptedProvider, ScriptedTurn};
use aanya_tools::ToolRegistry;
use aanya_types::{AgentEvent, SessionCommand, ToolCall, ToolCallId};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

fn tc(id: &str, name: &str, args: serde_json::Value) -> ToolCall {
    let map = args
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    ToolCall {
        id: ToolCallId::from(id),
        name: name.to_owned(),
        args: map,
    }
}

#[tokio::test]
async fn l4_scripted_e2e_open_wait_type_screenshot_close() -> Result<(), Box<dyn std::error::Error>>
{
    let ws = tempfile::tempdir()?;
    let orig_cwd = std::env::current_dir()?;
    std::env::set_current_dir(ws.path())?;

    let backend = Arc::new(
        MockBackend {
            apps: vec![AppEntry {
                id: AppId("xterm".into()),
                name: "XTerm".into(),
                exec: "xterm".into(),
                categories: vec!["System".into(), "TerminalEmulator".into()],
                source: AppSource::System,
                generic_name: Some("Terminal".into()),
                keywords: vec!["shell".into()],
                terminal: false,
            }],
            ..Default::default()
        }
        .with_windows(vec![Window {
            id: WindowId("0x99".into()),
            title: "xterm".into(),
            class: "XTerm".into(),
            workspace: "1".into(),
            x: 0,
            y: 0,
            width: 800,
            height: 600,
            focused: true,
            pid: Some(4242),
        }]),
    );
    let backend_dyn: Arc<dyn PlatformBackend> = backend.clone();

    let mut reg = ToolRegistry::new();
    let apps_toml = ws.path().join("apps.toml");
    register_all_desktop_tools(
        &mut reg,
        &backend_dyn,
        Some(apps_toml),
        Vec::new(),
        Vec::new(),
    );

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = load_config(&LoadConfigOptions {
        defaults_dir: Some(root.join("config")),
        global_dir: None,
        project_dir: None,
        ..Default::default()
    })?;

    let provider = Arc::new(ScriptedProvider::new(vec![
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "1",
                "desktop_app_open",
                serde_json::json!({ "app": "xterm", "wait_for_window": true }),
            )],
        },
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "2",
                "desktop_wait_for",
                serde_json::json!({ "window_class": "XTerm", "timeout_ms": 500 }),
            )],
        },
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "3",
                "desktop_focus_window",
                serde_json::json!({ "id": "0x99" }),
            )],
        },
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "4",
                "desktop_type_text",
                serde_json::json!({ "text": "echo FAM_OK\n" }),
            )],
        },
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "5",
                "desktop_screenshot",
                serde_json::json!({ "target": "screen", "path": "shot.png" }),
            )],
        },
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "6",
                "desktop_close_window",
                serde_json::json!({ "id": "0x99" }),
            )],
        },
        ScriptedTurn::Text("Opened, typed, captured shot.png, and closed xterm.".to_owned()),
    ]));

    let policy = PolicyOptions {
        mode: ApprovalMode::BypassSafe,
        tool_tier_overrides: cfg.policy.tool_tier_overrides,
        write_roots: vec![ws.path().to_path_buf()],
        strict_unknown_tools: true,
        ..Default::default()
    };

    let mut session = Session::spawn_with_policy(
        provider.clone(),
        Arc::new(reg),
        AgentConfig::default(),
        &policy,
        None,
    );
    session
        .send(SessionCommand::UserInput {
            text: "open xterm, wait, type, take screenshot, and close it".to_owned(),
        })
        .await?;

    let mut finished = String::new();
    let mut tool_errors = Vec::new();
    while let Some(ev) = session.next_event().await {
        match ev {
            AgentEvent::ToolResult {
                is_error: true,
                content,
                ..
            } => tool_errors.push(content),
            AgentEvent::Finish { response, .. } => {
                finished = response;
                break;
            }
            AgentEvent::Error { message } => {
                let _ = std::env::set_current_dir(&orig_cwd);
                return Err(format!("unexpected agent error: {message}").into());
            }
            _ => {}
        }
    }
    let _ = session.send(SessionCommand::Exit).await;
    let _ = std::env::set_current_dir(&orig_cwd);

    assert!(tool_errors.is_empty(), "tool errors: {tool_errors:?}");
    assert!(finished.contains("shot.png"));
    assert!(ws.path().join("shot.png").exists(), "shot.png missing");

    let launched = backend.launched.lock().map_err(|_| "lock")?.clone();
    assert_eq!(launched.len(), 1);
    assert_eq!(launched.first().map(|l| l.0.0.as_str()), Some("xterm"));

    let inputs = backend.inputs.lock().map_err(|_| "lock")?.clone();
    assert!(matches!(
        inputs.first(),
        Some(InputEvent::TypeText { text }) if text == "echo FAM_OK\n"
    ));

    let remaining_wins = backend.list_windows()?;
    assert!(remaining_wins.is_empty(), "window should be closed");
    assert!(!provider.recorded_requests().is_empty());
    Ok(())
}
