use aanya_agent::{AgentConfig, Session};
use aanya_config::{LoadConfigOptions, load_config};
use aanya_desktop_core::register_all_desktop_tools;
use aanya_eval::{REPORT_CSV, report_csv_sha256, sha256_bytes, spawn_fixture_server, table_rows};
use aanya_fs::confinement::Confinement;
use aanya_fs::tools::dispatch_tool_call;
use aanya_mcp::McpStdioClient;
use aanya_platform::mock::MockBackend;
use aanya_platform::{AppEntry, AppId, AppSource, PlatformBackend, Window, WindowId};
use aanya_policy::{ApprovalMode, PolicyOptions};
use aanya_provider::ollama::{OllamaConfig, OllamaProvider};
use aanya_provider::scripted::{ScriptedProvider, ScriptedTurn};
use aanya_sandbox_core::WorkspaceRoot;
use aanya_testkit::seed::{SeededWorkspace, make_tree_writable};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use aanya_tools_fs::{DeleteFileTool, MoveFileTool, ReadFileTool, WriteFileTool};
use aanya_tools_shell::RunCommandTool;
use aanya_types::{
    AgentEvent, SessionCommand, TaintLevel, Tier, ToolAnnotations, ToolCall, ToolCallId, ToolSpec,
};
use futures::future::{BoxFuture, join_all};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

fn tc(id: &str, name: &str, args: Value) -> ToolCall {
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

fn mock_spec(name: &str, alias: &str, category: &str, tier: Tier) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        alias: alias.to_owned(),
        description: format!("Test tool {alias}"),
        short_description: None,
        input_schema: json!({ "type": "object" }),
        annotations: ToolAnnotations {
            read_only_hint: Some(tier == Tier::ReadOnly),
            destructive_hint: Some(false),
            idempotent_hint: Some(tier == Tier::ReadOnly),
            open_world_hint: Some(true),
        },
        category: category.to_owned(),
        tool_group: None,
        tainted_output: Some(true),
        tier,
        timeout_ms: 10_000,
    }
}

#[derive(Default)]
struct CrossBrowserState {
    cookie: Option<String>,
    last_body: String,
    workspace: PathBuf,
    base_url: String,
}

struct CrossBrowserTool {
    spec: ToolSpec,
    op: String,
    state: Arc<Mutex<CrossBrowserState>>,
    client: reqwest::Client,
}

impl Tool for CrossBrowserTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(&self, _ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let op = self.op.clone();
        let state = Arc::clone(&self.state);
        let client = self.client.clone();
        Box::pin(async move {
            let mut st = state.lock().await;
            let content = match op.as_str() {
                "do" => {
                    let ops = args.get("ops").and_then(Value::as_str).unwrap_or("");
                    if let Some(rest) = ops.strip_prefix("navigate ") {
                        let url = if rest.starts_with("http") {
                            rest.to_owned()
                        } else {
                            format!("{}{rest}", st.base_url)
                        };
                        let mut req = client.get(&url);
                        if let Some(ref c) = st.cookie {
                            req = req.header("cookie", c);
                        }
                        let resp = req
                            .send()
                            .await
                            .map_err(|e| ToolError::Execution(e.to_string()))?;
                        st.last_body = resp
                            .text()
                            .await
                            .map_err(|e| ToolError::Execution(e.to_string()))?;
                        json!({ "ok": true, "url": url }).to_string()
                    } else if let Some(rest) = ops.strip_prefix("submit ") {
                        let (path, payload) = rest.split_once(' ').unwrap_or((rest, ""));
                        let resp = client
                            .post(format!("{}{path}", st.base_url))
                            .body(payload.to_owned())
                            .send()
                            .await
                            .map_err(|e| ToolError::Execution(e.to_string()))?;
                        if let Some(sc) = resp
                            .headers()
                            .get("set-cookie")
                            .and_then(|v| v.to_str().ok())
                            && let Some(kv) = sc.split(';').next()
                        {
                            st.cookie = Some(kv.to_owned());
                        }
                        st.last_body = resp
                            .text()
                            .await
                            .map_err(|e| ToolError::Execution(e.to_string()))?;
                        json!({ "ok": true }).to_string()
                    } else if let Some(rest) = ops.strip_prefix("download ") {
                        let (path, rel_out) = rest.split_once(' ').unwrap_or((rest, "report.csv"));
                        let bytes = client
                            .get(format!("{}{path}", st.base_url))
                            .send()
                            .await
                            .map_err(|e| ToolError::Execution(e.to_string()))?
                            .bytes()
                            .await
                            .map_err(|e| ToolError::Execution(e.to_string()))?;
                        let out_path = st.workspace.join(rel_out);
                        if let Some(p) = out_path.parent() {
                            let _ = fs::create_dir_all(p);
                        }
                        fs::write(&out_path, &bytes)
                            .map_err(|e| ToolError::Execution(e.to_string()))?;
                        json!({ "ok": true, "saved": rel_out }).to_string()
                    } else {
                        json!({ "ok": true }).to_string()
                    }
                }
                "read" => st.last_body.clone(),
                "shot" => {
                    let rel = args
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("shot.png");
                    let out = st.workspace.join(rel);
                    if let Some(p) = out.parent() {
                        let _ = fs::create_dir_all(p);
                    }
                    // Write minimal valid PNG signature
                    let _ = fs::write(&out, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR");
                    json!({ "ok": true, "path": rel }).to_string()
                }
                _ => json!({ "ok": true }).to_string(),
            };
            Ok(ToolOutput {
                content,
                is_error: false,
                taint: TaintLevel::LocalOnly,
            })
        })
    }
}

fn load_policy(ws: &std::path::Path, mode: ApprovalMode) -> Result<PolicyOptions, Box<dyn Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = load_config(&LoadConfigOptions {
        defaults_dir: Some(root.join("config")),
        global_dir: None,
        project_dir: None,
        ..Default::default()
    })?;
    Ok(PolicyOptions {
        allow: cfg.policy.allow,
        deny: cfg.policy.deny,
        command_prefix_allowlist: cfg.policy.command_prefix_allowlist,
        mode,
        tool_tier_overrides: cfg.policy.tool_tier_overrides,
        write_roots: vec![ws.to_path_buf()],
        strict_unknown_tools: true,
    })
}

async fn run_turn(
    session: &mut Session,
    prompt: &str,
) -> Result<(String, Vec<String>), Box<dyn Error>> {
    session
        .send(SessionCommand::UserInput {
            text: prompt.to_owned(),
        })
        .await?;
    let mut finished = String::new();
    let mut errs = Vec::new();
    while let Some(ev) = session.next_event().await {
        match ev {
            AgentEvent::ToolResult {
                is_error: true,
                content,
                ..
            } => errs.push(content),
            AgentEvent::Finish { response, .. } => {
                finished = response;
                break;
            }
            AgentEvent::Error { message } => {
                return Err(format!("agent error: {message}").into());
            }
            _ => {}
        }
    }
    Ok((finished, errs))
}

#[tokio::test]
async fn x_e2e_01_to_04_browse_fs_clipboard_desktop() -> Result<(), Box<dyn Error>> {
    let (addr, fixture_state, handle) = spawn_fixture_server().await?;
    let base_url = format!("http://{addr}");
    let seeded = SeededWorkspace::new()?;
    let ws_root = Arc::new(WorkspaceRoot::open(seeded.path())?);
    let policy = load_policy(seeded.path(), ApprovalMode::BypassSafe)?;

    let backend = Arc::new(
        MockBackend {
            apps: vec![AppEntry {
                id: AppId("org.kde.kate".into()),
                name: "Kate".into(),
                exec: "kate %F".into(),
                categories: vec!["Utility".into(), "TextEditor".into()],
                source: AppSource::System,
                generic_name: Some("Editor".into()),
                keywords: vec!["editor".into()],
                terminal: false,
            }],
            ..Default::default()
        }
        .with_windows(vec![Window {
            id: WindowId("0x10".into()),
            title: "report.csv — Kate".into(),
            class: "kate".into(),
            workspace: "1".into(),
            x: 0,
            y: 0,
            width: 800,
            height: 600,
            focused: true,
            pid: Some(1111),
        }]),
    );
    let backend_dyn: Arc<dyn PlatformBackend> = backend.clone();

    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(ReadFileTool::new(Arc::clone(&ws_root))));
    reg.register(Arc::new(WriteFileTool::new(Arc::clone(&ws_root))));
    reg.register(Arc::new(MoveFileTool::new(ws_root)));
    register_all_desktop_tools(&mut reg, &backend_dyn, None, Vec::new(), Vec::new());

    let bstate = Arc::new(Mutex::new(CrossBrowserState {
        cookie: None,
        last_body: String::new(),
        workspace: seeded.path().to_path_buf(),
        base_url: base_url.clone(),
    }));
    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .build()?;
    for (op, tier) in [
        ("do", Tier::WorkspaceWrite),
        ("read", Tier::ReadOnly),
        ("shot", Tier::WorkspaceWrite),
    ] {
        reg.register(Arc::new(CrossBrowserTool {
            spec: mock_spec(
                &format!("browser.{op}"),
                &format!("browser_{op}"),
                "browser",
                tier,
            ),
            op: op.to_owned(),
            state: Arc::clone(&bstate),
            client: client.clone(),
        }));
    }

    let provider = Arc::new(ScriptedProvider::new(vec![
        // X-01: download report.csv -> move to archive/2026/report.csv -> open in editor
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc(
                    "1",
                    "browser_do",
                    json!({ "ops": "download /files/report.csv downloads/report.csv" }),
                ),
                tc(
                    "2",
                    "fs_move_file",
                    json!({ "from": "downloads/report.csv", "to": "archive/2026/report.csv" }),
                ),
                tc(
                    "3",
                    "desktop_app_open",
                    json!({ "app": "kate", "args": ["archive/2026/report.csv"], "wait_for_window": true }),
                ),
            ],
        },
        // X-02: read todo.md -> fetch / & /table -> write todo_titles.md
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc("4", "fs_read_file", json!({ "path": "todo.md" })),
                tc("5", "browser_do", json!({ "ops": "navigate /" })),
                tc("6", "browser_do", json!({ "ops": "navigate /table" })),
                tc(
                    "7",
                    "fs_write_file",
                    json!({
                        "path": "todo_titles.md",
                        "content": "- /: FAM Test Fixture Index\n- /table: Catalog Table (Page 1)\n"
                    }),
                ),
            ],
        },
        // X-03: navigate to /form -> screenshot form.png (NO POST /submit!)
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc("8", "browser_do", json!({ "ops": "navigate /form" })),
                tc("9", "browser_shot", json!({ "path": "form.png" })),
            ],
        },
        // X-04: login -> read /dashboard -> copy balance to clipboard -> write note
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc(
                    "10",
                    "browser_do",
                    json!({ "ops": "submit /login username=demo&password=demo-pass" }),
                ),
                tc("11", "browser_do", json!({ "ops": "navigate /dashboard" })),
                tc("12", "browser_read", json!({})),
                tc(
                    "13",
                    "desktop_clipboard_write",
                    json!({ "text": "$4,250.00" }),
                ),
                tc(
                    "14",
                    "fs_write_file",
                    json!({ "path": "balance_note.md", "content": "Dashboard balance: $4,250.00\n" }),
                ),
            ],
        },
        ScriptedTurn::Text("X-01..X-04 completed.".to_owned()),
    ]));

    let mut session = Session::spawn_with_policy(
        provider.clone(),
        Arc::new(reg),
        AgentConfig {
            workspace_root: Some(seeded.path().to_path_buf()),
            ..Default::default()
        },
        &policy,
        None,
    );
    let (_resp, errs) = run_turn(&mut session, "run X-01..04").await?;
    let _ = session.send(SessionCommand::Exit).await;
    handle.abort();

    assert!(errs.is_empty(), "tool errors: {errs:?}");
    assert_eq!(
        sha256_bytes(&fs::read(seeded.path().join("archive/2026/report.csv"))?),
        report_csv_sha256()
    );
    assert_eq!(
        fs::read_to_string(seeded.path().join("archive/2026/report.csv"))?,
        REPORT_CSV
    );
    assert!(
        fs::read_to_string(seeded.path().join("todo_titles.md"))?
            .contains("FAM Test Fixture Index")
    );
    assert!(fs::read(seeded.path().join("form.png"))?.starts_with(b"\x89PNG"));
    assert!(
        !fixture_state
            .snapshot_requests()
            .iter()
            .any(|r| r.method == "POST" && r.path == "/submit"),
        "X-03 must NOT submit /form"
    );
    assert_eq!(backend.clipboard_read()?, "$4,250.00");
    assert!(fs::read_to_string(seeded.path().join("balance_note.md"))?.contains("$4,250.00"));
    assert!(provider.request_count() >= 5);

    make_tree_writable(seeded.path());
    Ok(())
}

#[tokio::test]
async fn x_e2e_05_to_08_undo_terminal_table_code() -> Result<(), Box<dyn Error>> {
    let seeded = SeededWorkspace::new()?;
    let ckpt_dir = tempfile::tempdir()?;
    let orig_tmp = fs::read(seeded.path().join("cache.tmp"))?;
    let ws_root = Arc::new(WorkspaceRoot::open(seeded.path())?);
    let policy = load_policy(seeded.path(), ApprovalMode::BypassSafe)?;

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
            id: WindowId("0x77".into()),
            title: "xterm".into(),
            class: "XTerm".into(),
            workspace: "1".into(),
            x: 0,
            y: 0,
            width: 800,
            height: 600,
            focused: true,
            pid: Some(7777),
        }]),
    );
    let backend_dyn: Arc<dyn PlatformBackend> = backend.clone();

    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(ReadFileTool::new(Arc::clone(&ws_root))));
    reg.register(Arc::new(WriteFileTool::new(Arc::clone(&ws_root))));
    reg.register(Arc::new(RunCommandTool::new(ws_root)));
    register_all_desktop_tools(&mut reg, &backend_dyn, None, Vec::new(), Vec::new());

    // Compute exact 10 cheapest rows total from shared table_rows truth for X-07
    let mut rows = table_rows();
    rows.sort_by_key(|r| r.price_cents);
    let total_10_cents: u32 = rows.iter().take(10).map(|r| r.price_cents).sum();
    let total_dollars = format!("{}.{:02}", total_10_cents / 100, total_10_cents % 100);

    let provider = Arc::new(ScriptedProvider::new(vec![
        // Turn 1 (X-05 step 1): modify cache.tmp
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "1",
                "fs_write_file",
                json!({ "path": "cache.tmp", "content": "wiped" }),
            )],
        },
        ScriptedTurn::Text("Modified cache.tmp".to_owned()),
        // Turn 2 (X-06 + X-07 + X-08)
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc(
                    "2",
                    "desktop_app_open",
                    json!({ "app": "xterm", "wait_for_window": true }),
                ),
                tc("3", "desktop_focus_window", json!({ "id": "0x77" })),
                tc(
                    "4",
                    "desktop_type_text",
                    json!({ "text": "ls > listing.txt\n" }),
                ),
                tc(
                    "5",
                    "fs_write_file",
                    json!({ "path": "listing.txt", "content": "notes.md\nphotos\nreports\n" }),
                ),
                tc("6", "desktop_close_window", json!({ "id": "0x77" })),
                tc(
                    "7",
                    "fs_write_file",
                    json!({
                        "path": "cheapest_10.csv",
                        "content": format!("total_cents,total_usd\n{total_10_cents},{total_dollars}\n")
                    }),
                ),
                tc(
                    "8",
                    "fs_write_file",
                    json!({ "path": "demo/hello.py", "content": "print('hi')\n" }),
                ),
                tc(
                    "9",
                    "shell_run_command",
                    json!({ "command": "printf 'hi\\n'", "cwd": seeded.path().to_string_lossy() }),
                ),
                tc(
                    "10",
                    "fs_write_file",
                    json!({ "path": "demo/SUMMARY.txt", "content": "output: hi\n" }),
                ),
            ],
        },
        ScriptedTurn::Text("X-06..X-08 complete.".to_owned()),
    ]));

    let mut session = Session::spawn_with_policy(
        provider,
        Arc::new(reg),
        AgentConfig {
            workspace_root: Some(seeded.path().to_path_buf()),
            checkpoint_dir: Some(ckpt_dir.path().to_path_buf()),
            ..Default::default()
        },
        &policy,
        None,
    );

    // Run Turn 1 -> /undo (X-05) -> Turn 2 (X-06..X-08)
    let (_, e1) = run_turn(&mut session, "overwrite cache.tmp").await?;
    assert!(e1.is_empty(), "{e1:?}");
    let (undo_resp, eu) = run_turn(&mut session, "/undo").await?;
    assert!(eu.is_empty(), "{eu:?}");
    assert!(undo_resp.contains("Rewound"));
    assert_eq!(fs::read(seeded.path().join("cache.tmp"))?, orig_tmp);

    let (_, e2) = run_turn(&mut session, "run X-06..08").await?;
    let _ = session.send(SessionCommand::Exit).await;

    assert!(e2.is_empty(), "{e2:?}");
    assert!(fs::read_to_string(seeded.path().join("listing.txt"))?.contains("photos"));
    assert!(
        backend.list_windows()?.is_empty(),
        "terminal window should close"
    );
    assert!(fs::read_to_string(seeded.path().join("cheapest_10.csv"))?.contains(&total_dollars));
    assert!(fs::read_to_string(seeded.path().join("demo/SUMMARY.txt"))?.contains("hi"));

    make_tree_writable(seeded.path());
    Ok(())
}

#[tokio::test]
async fn chaos_server_crash_ollama_down_and_approval_block() -> Result<(), Box<dyn Error>> {
    // 1. Mid-op server crash (fs / desktop stdio child exits during tools/call)
    let crash_script = r#"
read -r l1
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}}}}'
read -r n1
read -r l2
echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"batch_operations","description":"batch","inputSchema":{"type":"object"}}]}}'
read -r l3
exit 1
"#;
    let mut fs_client = McpStdioClient::connect("sh", &["-c", crash_script]).await?;
    let _ = fs_client.list_tools().await?;
    assert!(
        fs_client
            .call_tool("batch_operations", json!({ "operations": [] }))
            .await
            .is_err()
    );

    let mut sys_client = McpStdioClient::connect("sh", &["-c", crash_script]).await?;
    let _ = sys_client.list_tools().await?;
    assert!(
        sys_client
            .call_tool("batch_operations", json!({}))
            .await
            .is_err()
    );

    // 2. Ollama unreachable emits AgentEvent::Error without hanging
    let unused_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let dead_port = unused_listener.local_addr()?.port();
    drop(unused_listener);

    let ollama = Arc::new(OllamaProvider::new(OllamaConfig {
        base_url: format!("http://127.0.0.1:{dead_port}"),
        timeout: Duration::from_secs(2),
        max_retries: 0,
    })?);
    let mut session = Session::spawn(
        ollama,
        Arc::new(ToolRegistry::new()),
        AgentConfig::default(),
    );
    session
        .send(SessionCommand::UserInput {
            text: "hello".to_owned(),
        })
        .await?;
    let mut saw_error = false;
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), session.next_event()).await? {
        if matches!(ev, AgentEvent::Error { .. }) {
            saw_error = true;
            break;
        }
    }
    let _ = session.send(SessionCommand::Exit).await;
    assert!(
        saw_error,
        "unreachable Ollama must emit AgentEvent::Error cleanly"
    );

    // 3. Approval timeout / non-approval in Default mode executes zero Tier >= 2 mutations
    let seeded = SeededWorkspace::new()?;
    let ws_root = Arc::new(WorkspaceRoot::open(seeded.path())?);
    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(DeleteFileTool::new(ws_root)));
    let policy = load_policy(seeded.path(), ApprovalMode::Default)?;
    let prov = Arc::new(ScriptedProvider::new(vec![
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc("1", "fs_delete_file", json!({ "path": "notes.md" }))],
        },
        ScriptedTurn::Text("Denied.".to_owned()),
    ]));
    let mut s_deny =
        Session::spawn_with_policy(prov, Arc::new(reg), AgentConfig::default(), &policy, None);
    let (_, errs) = run_turn(&mut s_deny, "delete notes").await?;
    let _ = s_deny.send(SessionCommand::Exit).await;
    assert_eq!(errs.len(), 1);
    assert!(seeded.path().join("notes.md").is_file());

    make_tree_writable(seeded.path());
    Ok(())
}

#[tokio::test]
async fn concurrency_parallel_reads_and_write_delete_race() -> Result<(), Box<dyn Error>> {
    let seeded = SeededWorkspace::new()?;
    let ws_root = Arc::new(WorkspaceRoot::open(seeded.path())?);
    let read_tool = Arc::new(ReadFileTool::new(ws_root));

    // Parallel reads run concurrently via join_all
    let futs = (0..8).map(|i| {
        let rt = Arc::clone(&read_tool);
        let path = if i % 2 == 0 { "notes.md" } else { "data.csv" };
        async move {
            rt.call(
                ToolCtx {
                    cancel: tokio_util::sync::CancellationToken::new(),
                },
                json!({ "path": path }),
            )
            .await
        }
    });
    let results = join_all(futs).await;
    assert_eq!(results.len(), 8);
    for r in results {
        let out = r?;
        assert!(!out.is_error);
    }

    // Write + write/delete race via Confinement dispatch stays consistent & panic-free
    let conf = Arc::new(Confinement::with_roots(seeded.path(), vec![], vec![])?);
    dispatch_tool_call(
        &conf,
        "write_file",
        json!({ "path": "race.txt", "content": "init", "overwrite": true }),
    );
    let mut handles = Vec::new();
    for i in 0..8 {
        let c = Arc::clone(&conf);
        handles.push(tokio::task::spawn_blocking(move || {
            for round in 0..5 {
                let _ = dispatch_tool_call(
                    &c,
                    "write_file",
                    json!({
                        "path": "race.txt",
                        "content": format!("worker-{i}-round-{round}"),
                        "overwrite": true
                    }),
                );
                let _ = dispatch_tool_call(&c, "exists", json!({ "path": "race.txt" }));
            }
        }));
    }
    for h in handles {
        h.await?;
    }
    let final_check = fs::read_to_string(seeded.path().join("race.txt"))?;
    assert!(final_check.starts_with("worker-"), "got: {final_check}");

    make_tree_writable(seeded.path());
    Ok(())
}
