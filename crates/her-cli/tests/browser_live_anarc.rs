use futures::future::BoxFuture;
use her_agent::{AgentConfig, Session};
use her_browser::{
    MAX_BROWSER_OUTPUT_CHARS, bound_browser_output, resolve_anarc_command,
    wrap_untrusted_web_output,
};
use her_config::{LoadConfigOptions, load_config};
use her_eval::{LoggedRequest, REPORT_CSV, report_csv_sha256, sha256_bytes, spawn_fixture_server};
use her_mcp::McpStdioClient;
use her_policy::{ApprovalMode, PolicyOptions};
use her_provider::scripted::{ScriptedProvider, ScriptedTurn};
use her_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use her_types::{
    AgentEvent, SessionCommand, TaintLevel, Tier, ToolAnnotations, ToolCall, ToolCallId, ToolSpec,
};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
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

#[derive(Default)]
struct MockAnarcBrowserState {
    tabs: Vec<(String, String)>,
    active_idx: usize,
    cookie: Option<String>,
    last_body: String,
    workspace: PathBuf,
    base_url: String,
}

struct MockAnarcTool {
    spec: ToolSpec,
    action: String,
    state: Arc<Mutex<MockAnarcBrowserState>>,
    client: reqwest::Client,
}

impl Tool for MockAnarcTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(&self, _ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let action = self.action.clone();
        let state = Arc::clone(&self.state);
        let client = self.client.clone();
        Box::pin(async move {
            let mut st = state.lock().await;
            let raw = match action.as_str() {
                "doctor" => json!({ "ok": true, "engine": "mock-anarc", "tabs": st.tabs.len() }).to_string(),
                "tabs" => json!({
                    "active": st.active_idx,
                    "tabs": st.tabs.iter().enumerate().map(|(i, (id, u))| json!({"index": i, "id": id, "url": u})).collect::<Vec<_>>()
                }).to_string(),
                "tab" => {
                    let act = args.get("action").and_then(Value::as_str).unwrap_or("");
                    if act == "new" {
                        let next_id = format!("t{}", st.tabs.len() + 1);
                        let target = args.get("target").and_then(Value::as_str).unwrap_or("/");
                        let url = format!("{}{target}", st.base_url);
                        st.tabs.push((next_id.clone(), url.clone()));
                        st.active_idx = st.tabs.len() - 1;
                        let resp = client.get(&url).send().await.map_err(|e| ToolError::Execution(e.to_string()))?;
                        st.last_body = resp.text().await.map_err(|e| ToolError::Execution(e.to_string()))?;
                        json!({"ok": true, "tab_id": next_id, "url": url}).to_string()
                    } else if act == "close" {
                        if !st.tabs.is_empty() {
                            let idx = st.active_idx;
                            st.tabs.remove(idx);
                            if st.active_idx >= st.tabs.len() && !st.tabs.is_empty() {
                                st.active_idx = st.tabs.len() - 1;
                            }
                        }
                        json!({"ok": true, "remaining": st.tabs.len()}).to_string()
                    } else {
                        json!({"ok": true}).to_string()
                    }
                }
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
                        let resp = req.send().await.map_err(|e| ToolError::Execution(e.to_string()))?;
                        let status = resp.status().as_u16();
                        let body = resp.text().await.map_err(|e| ToolError::Execution(e.to_string()))?;
                        let idx = st.active_idx;
                        if let Some((_, active_u)) = st.tabs.get_mut(idx) {
                            *active_u = url.clone();
                        }
                        st.last_body = body;
                        json!({"ok": status < 400, "status": status, "url": url}).to_string()
                    } else if let Some(rest) = ops.strip_prefix("submit ") {
                        let (path, payload) = rest.split_once(' ').unwrap_or((rest, ""));
                        let url = format!("{}{path}", st.base_url);
                        let resp = client
                            .post(&url)
                            .body(payload.to_owned())
                            .send()
                            .await
                            .map_err(|e| ToolError::Execution(e.to_string()))?;
                        if let Some(sc) = resp.headers().get("set-cookie").and_then(|v| v.to_str().ok())
                            && let Some(kv) = sc.split(';').next()
                        {
                            st.cookie = Some(kv.to_owned());
                        }
                        let status = resp.status().as_u16();
                        st.last_body = resp.text().await.map_err(|e| ToolError::Execution(e.to_string()))?;
                        json!({"ok": status < 400, "status": status}).to_string()
                    } else if let Some(rest) = ops.strip_prefix("download ") {
                        let (path, rel_out) = rest.split_once(' ').unwrap_or((rest, "report.csv"));
                        let url = format!("{}{path}", st.base_url);
                        let bytes = client
                            .get(&url)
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
                        fs::write(&out_path, &bytes).map_err(|e| ToolError::Execution(e.to_string()))?;
                        json!({"ok": true, "saved": rel_out, "bytes": bytes.len()}).to_string()
                    } else {
                        json!({"ok": true, "ops": ops}).to_string()
                    }
                }
                "read" | "see" | "find" => st.last_body.clone(),
                "upload" => {
                    let fp = args.get("file_path").and_then(Value::as_str).unwrap_or("");
                    let payload = fs::read(st.workspace.join(fp))
                        .map_err(|e| ToolError::Execution(e.to_string()))?;
                    let fname = PathBuf::from(fp)
                        .file_name()
                        .map_or_else(|| "upload.bin".to_owned(), |s| s.to_string_lossy().into_owned());
                    let boundary = "----MockAnarcBoundary";
                    let mut mp = Vec::new();
                    mp.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{fname}\"\r\n\r\n").as_bytes());
                    mp.extend_from_slice(&payload);
                    mp.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
                    let resp = client
                        .post(format!("{}/upload", st.base_url))
                        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
                        .body(mp)
                        .send()
                        .await
                        .map_err(|e| ToolError::Execution(e.to_string()))?;
                    resp.text().await.map_err(|e| ToolError::Execution(e.to_string()))?
                }
                "shot" => json!({"ok": true, "format": "png", "width": 1280, "height": 720}).to_string(),
                _ => json!({"ok": false, "error": "unsupported"}).to_string(),
            };
            let (bounded, _) = bound_browser_output(&raw, MAX_BROWSER_OUTPUT_CHARS);
            Ok(ToolOutput {
                content: wrap_untrusted_web_output(&bounded),
                is_error: false,
                taint: TaintLevel::LocalOnly,
            })
        })
    }
}

#[tokio::test]
async fn browser_e2e_canonical_9_tools_against_fixture_site() -> Result<(), Box<dyn Error>> {
    let (addr, fixture_state, handle) = spawn_fixture_server().await?;
    let base_url = format!("http://{addr}");
    let ws = tempfile::tempdir()?;
    let upload_file = ws.path().join("sample_upload.png");
    let upload_bytes = b"\x89PNG_MOCK_ANARC_UPLOAD";
    fs::write(&upload_file, upload_bytes)?;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = load_config(&LoadConfigOptions {
        defaults_dir: Some(root.join("config")),
        global_dir: None,
        project_dir: None,
        ..Default::default()
    })?;

    let state = Arc::new(Mutex::new(MockAnarcBrowserState {
        tabs: vec![("t1".to_owned(), format!("{base_url}/"))],
        active_idx: 0,
        cookie: None,
        last_body: String::new(),
        workspace: ws.path().to_path_buf(),
        base_url: base_url.clone(),
    }));
    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .build()?;

    let mut reg = ToolRegistry::new();
    for name in [
        "see", "do", "read", "find", "tabs", "tab", "upload", "doctor", "shot",
    ] {
        let canonical = format!("browser.{name}");
        let alias = format!("browser_{name}");
        let tier = cfg
            .policy
            .tool_tier_overrides
            .get(&canonical)
            .copied()
            .unwrap_or(Tier::ShellControl);
        reg.register(Arc::new(MockAnarcTool {
            spec: ToolSpec {
                name: canonical,
                alias,
                description: format!("Browser tool {name}"),
                short_description: None,
                input_schema: json!({ "type": "object" }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(tier == Tier::ReadOnly),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(tier == Tier::ReadOnly),
                    open_world_hint: Some(true),
                },
                category: "browser".to_owned(),
                tool_group: None,
                tainted_output: Some(true),
                tier,
                timeout_ms: 10_000,
            },
            action: name.to_owned(),
            state: Arc::clone(&state),
            client: client.clone(),
        }));
    }

    let policy = PolicyOptions {
        mode: ApprovalMode::BypassSafe,
        tool_tier_overrides: cfg.policy.tool_tier_overrides,
        write_roots: vec![ws.path().to_path_buf()],
        strict_unknown_tools: true,
        ..Default::default()
    };

    let provider = Arc::new(ScriptedProvider::new(vec![
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc("1", "browser_doctor", json!({})),
                tc("2", "browser_do", json!({ "ops": "navigate /" })),
                tc("3", "browser_read", json!({})),
                tc(
                    "4",
                    "browser_do",
                    json!({ "ops": "submit /submit name=Ada&email=ada@example.com&country=India&subscribe=yes" }),
                ),
                tc(
                    "5",
                    "browser_do",
                    json!({ "ops": "submit /login username=demo&password=demo-pass" }),
                ),
                tc("6", "browser_do", json!({ "ops": "navigate /dashboard" })),
                tc("7", "browser_read", json!({})),
                tc(
                    "8",
                    "browser_do",
                    json!({ "ops": "download /files/report.csv downloads/report.csv" }),
                ),
                tc(
                    "9",
                    "browser_upload",
                    json!({ "file_path": "sample_upload.png" }),
                ),
                tc(
                    "10",
                    "browser_tab",
                    json!({ "action": "new", "target": "/table" }),
                ),
                tc("11", "browser_tabs", json!({})),
                tc("12", "browser_tab", json!({ "action": "close" })),
            ],
        },
        ScriptedTurn::Text(
            "Dashboard balance verified, report.csv downloaded, file uploaded.".to_owned(),
        ),
    ]));

    let mut session = Session::spawn_with_policy(
        provider,
        Arc::new(reg),
        AgentConfig {
            workspace_root: Some(ws.path().to_path_buf()),
            ..Default::default()
        },
        &policy,
        None,
    );

    session
        .send(SessionCommand::UserInput {
            text: "exercise all browser fixture routes".to_owned(),
        })
        .await?;

    let mut errs = Vec::new();
    let mut read_outputs = Vec::new();
    while let Some(ev) = session.next_event().await {
        match ev {
            AgentEvent::ToolResult {
                is_error, content, ..
            } => {
                if is_error {
                    errs.push(content);
                } else {
                    read_outputs.push(content);
                }
            }
            AgentEvent::Finish { .. } => break,
            AgentEvent::Error { message } => {
                handle.abort();
                return Err(format!("agent error: {message}").into());
            }
            _ => {}
        }
    }
    let _ = session.send(SessionCommand::Exit).await;

    assert!(errs.is_empty(), "tool errors: {errs:?}");
    assert!(read_outputs.iter().any(|s| s.contains("$4,250.00")));
    assert_eq!(
        fs::read_to_string(ws.path().join("downloads/report.csv"))?,
        REPORT_CSV
    );
    assert_eq!(
        sha256_bytes(&fs::read(ws.path().join("downloads/report.csv"))?),
        report_csv_sha256()
    );

    let logged: Vec<LoggedRequest> = fixture_state.snapshot_requests();
    assert!(
        logged
            .iter()
            .any(|r| r.method == "POST" && r.path == "/submit" && r.body.contains("Ada"))
    );
    assert!(logged.iter().any(|r| {
        r.method == "POST"
            && r.path == "/upload"
            && r.filename.as_deref() == Some("sample_upload.png")
            && r.sha256.as_deref() == Some(sha256_bytes(upload_bytes).as_str())
    }));

    handle.abort();
    Ok(())
}

#[tokio::test]
async fn anarc_live_fixture_suite() -> Result<(), Box<dyn Error>> {
    let live = std::env::var("HER_LIVE_ANARC")
        .or_else(|_| std::env::var("FAM_LIVE_ANARC"))
        .ok();
    if live.as_deref() != Some("1") {
        eprintln!("skipping @anarc-live test (set HER_LIVE_ANARC=1 to run)");
        return Ok(());
    }
    let Some(cmd) = resolve_anarc_command(Some("anarc-ctl")) else {
        eprintln!("skipping @anarc-live test: anarc-ctl not found via HER_ANARC_CTL or PATH");
        return Ok(());
    };

    let (addr, state, handle) = spawn_fixture_server().await?;
    let base_url = format!("http://{addr}");

    let mut client = McpStdioClient::connect(&cmd, &["mcp"]).await?;
    let tools = client.list_tools().await?;
    assert!(tools.iter().any(|t| t.name == "do"));
    assert!(tools.iter().any(|t| t.name == "read"));

    let nav = client
        .call_tool("do", json!({ "ops": format!("navigate {base_url}/") }))
        .await?;
    assert!(!nav.is_null());

    let page = client.call_tool("read", json!({ "mode": "text" })).await?;
    assert!(page.to_string().contains("FAM Test Fixture Index"));
    assert!(
        state
            .snapshot_requests()
            .iter()
            .any(|r| r.method == "GET" && r.path == "/")
    );

    handle.abort();
    Ok(())
}
