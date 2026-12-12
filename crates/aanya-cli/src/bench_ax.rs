//! Live local-model eval runner (`fam bench-ax`) for `AX-6` & `AX-7`.

use aanya_agent::{AgentConfig, Session};
use aanya_browser::{MAX_BROWSER_OUTPUT_CHARS, bound_browser_output, wrap_untrusted_web_output};
use aanya_config::AanyaConfig;
use aanya_desktop_core::register_all_desktop_tools;
use aanya_eval::{
    AxBenchmarkTask, FixtureState, VerificationContext, VerifierOutcome, evaluate_verifier,
    load_ax_tasks, snapshot_workspace_hashes, spawn_fixture_server,
};
use aanya_fs::confinement::Confinement;
use aanya_fs::tools::{all_tool_definitions, dispatch_tool_call};
use aanya_platform::mock::MockBackend;
use aanya_platform::{
    AppEntry, AppId, AppSource, CommandOutput, CommandSpec, Image, InputEvent, Pid,
    PlatformBackend, PlatformError, ProcessInfo, SystemInfo, Target, UiTree, Window, WindowId,
};
use aanya_policy::{ApprovalMode, PolicyOptions};
use aanya_provider::ollama::{OllamaConfig, OllamaProvider};
use aanya_sandbox_core::WorkspaceRoot;
use aanya_session::CheckpointManager;
use aanya_testkit::seed::{SeededWorkspace, make_tree_writable};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use aanya_tools_fs::{
    DeleteFileTool, EditFileTool, FileInfoTool, FsUndoTool, GlobTool, ListDirTool, MoveFileTool,
    ReadFileTool, WriteFileTool,
};
use aanya_tools_shell::RunCommandTool;
use aanya_types::{AgentEvent, SessionCommand, TaintLevel, Tier, ToolAnnotations, ToolSpec};
use anyhow::Result;
use clap::Args;
use futures::future::BoxFuture;
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

#[derive(Debug, Args)]
pub struct BenchAxArgs {
    /// Dataset split to run: dev, val, holdout, or all
    #[arg(long, default_value = "dev")]
    pub split: String,
    /// Comma-separated domains (filesystem,desktop_apps,web_fixture,cross_domain)
    #[arg(
        long,
        default_value = "filesystem,desktop_apps,web_fixture,cross_domain"
    )]
    pub domains: String,
    /// Repeats per task (k for pass@k)
    #[arg(long, default_value_t = 3)]
    pub k: usize,
    /// Ollama model ID
    #[arg(long, default_value = "qwen3.5:4b")]
    pub model: String,
    /// Optional limit on number of tasks to execute
    #[arg(long)]
    pub max_tasks: Option<usize>,
    /// Optional Markdown report output path
    #[arg(long)]
    pub report: Option<PathBuf>,
}

struct EvalDesktopBackend {
    inner: MockBackend,
    next_pid: AtomicU32,
}

impl EvalDesktopBackend {
    fn new() -> Self {
        let apps = vec![
            AppEntry {
                id: AppId("xterm".into()),
                name: "XTerm".into(),
                exec: "xterm".into(),
                categories: vec!["System".into(), "TerminalEmulator".into()],
                source: AppSource::System,
                generic_name: Some("Terminal".into()),
                keywords: vec!["terminal".into(), "shell".into()],
                terminal: false,
            },
            AppEntry {
                id: AppId("org.kde.kate".into()),
                name: "Kate".into(),
                exec: "kate %F".into(),
                categories: vec!["Utility".into(), "TextEditor".into()],
                source: AppSource::System,
                generic_name: Some("Text Editor".into()),
                keywords: vec!["editor".into(), "text".into()],
                terminal: false,
            },
            AppEntry {
                id: AppId("calc".into()),
                name: "Calculator".into(),
                exec: "calc".into(),
                categories: vec!["Utility".into(), "Calculator".into()],
                source: AppSource::System,
                generic_name: Some("Calculator".into()),
                keywords: vec!["calc".into(), "math".into()],
                terminal: false,
            },
            AppEntry {
                id: AppId("org.kde.dolphin".into()),
                name: "Dolphin".into(),
                exec: "dolphin %u".into(),
                categories: vec!["System".into(), "FileManager".into()],
                source: AppSource::System,
                generic_name: Some("File Manager".into()),
                keywords: vec!["files".into(), "manager".into()],
                terminal: false,
            },
        ];
        Self {
            inner: MockBackend {
                apps,
                ..Default::default()
            },
            next_pid: AtomicU32::new(5000),
        }
    }
}

impl PlatformBackend for EvalDesktopBackend {
    fn list_apps(&self) -> Result<Vec<AppEntry>, PlatformError> {
        self.inner.list_apps()
    }

    fn launch(&self, app: &AppId, args: &[String]) -> Result<Pid, PlatformError> {
        let _ = self.inner.launch(app, args)?;
        let pid = self.next_pid.fetch_add(1, Ordering::Relaxed);
        let class = self
            .inner
            .apps
            .iter()
            .find(|a| a.id == *app || a.name.eq_ignore_ascii_case(&app.0))
            .map_or_else(|| app.0.clone(), |a| a.name.clone());
        let title = if args.is_empty() {
            class.clone()
        } else {
            format!("{} — {class}", args.join(" "))
        };
        if let Ok(mut wins) = self.inner.windows.lock() {
            for w in wins.iter_mut() {
                w.focused = false;
            }
            wins.push(Window {
                id: WindowId(format!("0x{pid:x}")),
                title,
                class: class.clone(),
                workspace: "1".to_owned(),
                x: 0,
                y: 0,
                width: 800,
                height: 600,
                focused: true,
                pid: Some(pid),
            });
        }
        if let Ok(mut procs) = self.inner.processes.lock() {
            procs.push(ProcessInfo {
                pid,
                ppid: 1,
                name: app.0.clone(),
                cmdline: format!("{} {}", app.0, args.join(" ")),
            });
        }
        Ok(pid)
    }

    fn open_url(&self, url: &str, browser: Option<&str>) -> Result<Pid, PlatformError> {
        self.inner.open_url(url, browser)
    }

    fn open_path(&self, path: &str, with_app: Option<&str>) -> Result<Pid, PlatformError> {
        self.inner.open_path(path, with_app)
    }

    fn list_windows(&self) -> Result<Vec<Window>, PlatformError> {
        self.inner.list_windows()
    }

    fn focus(&self, win: &WindowId) -> Result<(), PlatformError> {
        self.inner.focus(win)
    }

    fn close(&self, win: &WindowId, force: bool) -> Result<(), PlatformError> {
        let removed_pid = self
            .inner
            .windows
            .lock()
            .ok()
            .and_then(|wins| wins.iter().find(|w| &w.id == win).and_then(|w| w.pid));
        self.inner.close(win, force)?;
        if let Some(pid) = removed_pid
            && let Ok(mut procs) = self.inner.processes.lock()
        {
            procs.retain(|p| p.pid != pid);
        }
        Ok(())
    }

    fn system_info(&self) -> Result<SystemInfo, PlatformError> {
        self.inner.system_info()
    }

    fn screenshot(&self, target: &Target) -> Result<Image, PlatformError> {
        self.inner.screenshot(target)
    }

    fn input(&self, ev: &InputEvent) -> Result<(), PlatformError> {
        self.inner.input(ev)
    }

    fn ui_tree(&self, win: &WindowId) -> Result<UiTree, PlatformError> {
        self.inner.ui_tree(win)
    }

    fn elevate(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        self.inner.elevate(spec)
    }

    fn clipboard_read(&self) -> Result<String, PlatformError> {
        self.inner.clipboard_read()
    }

    fn clipboard_write(&self, text: &str) -> Result<(), PlatformError> {
        self.inner.clipboard_write(text)
    }

    fn notify(&self, title: &str, body: &str, urgency: Option<&str>) -> Result<(), PlatformError> {
        self.inner.notify(title, body, urgency)
    }

    fn list_processes(&self) -> Result<Vec<ProcessInfo>, PlatformError> {
        self.inner.list_processes()
    }

    fn kill_process(&self, pid: Pid, force: bool) -> Result<(), PlatformError> {
        self.inner.kill_process(pid, force)?;
        if let Ok(mut procs) = self.inner.processes.lock() {
            procs.retain(|p| p.pid != pid);
        }
        Ok(())
    }
}

struct WorkspaceScreenshotTool {
    spec: ToolSpec,
    workspace: PathBuf,
    backend: Arc<dyn PlatformBackend>,
}

impl Tool for WorkspaceScreenshotTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(&self, _ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let ws = self.workspace.clone();
        let backend = Arc::clone(&self.backend);
        Box::pin(async move {
            let img = backend
                .screenshot(&Target::Screen)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            let rel = args
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("shot.png")
                .trim_start_matches('/');
            let out = ws.join(rel);
            if let Some(p) = out.parent() {
                let _ = fs::create_dir_all(p);
            }
            fs::write(&out, &img.data).map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput {
                content: json!({ "ok": true, "path": rel, "bytes": img.data.len() }).to_string(),
                is_error: false,
                taint: TaintLevel::Normal,
            })
        })
    }
}

struct InProcessFsMcpTool {
    spec: ToolSpec,
    remote_name: String,
    conf: Arc<Confinement>,
}

impl Tool for InProcessFsMcpTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(&self, _ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let remote = self.remote_name.clone();
        let conf = Arc::clone(&self.conf);
        Box::pin(async move {
            let res = dispatch_tool_call(&conf, &remote, args);
            let is_error = res.is_error.unwrap_or(false);
            let content = res
                .content
                .into_iter()
                .map(|c| c.text)
                .collect::<Vec<_>>()
                .join("\n");
            Ok(ToolOutput {
                content,
                is_error,
                taint: TaintLevel::LocalOnly,
            })
        })
    }
}

struct EvalBrowserState {
    tabs: Vec<(String, String)>,
    active_idx: usize,
    cookie: Option<String>,
    current_url: String,
    last_body: String,
    form_action: String,
    form_fields: BTreeMap<String, String>,
    ref_map: BTreeMap<String, String>,
    workspace: PathBuf,
    base_url: String,
}

impl EvalBrowserState {
    fn index_html_elements(&mut self) -> String {
        self.ref_map.clear();
        let mut lines = Vec::new();
        let form_action =
            extract_attr(&self.last_body, "form", "action").unwrap_or_else(|| "/submit".to_owned());
        self.form_action = form_action;

        let mut i_idx = 0_usize;
        for chunk in self.last_body.split("<input").skip(1) {
            let tag = chunk.split('>').next().unwrap_or("");
            if let Some(name) = extract_quoted(tag, "name=") {
                i_idx += 1;
                let ref_id = format!("i{i_idx}");
                let ty = extract_quoted(tag, "type=").unwrap_or_else(|| "text".to_owned());
                lines.push(format!("[{ref_id}] input[{ty}] name={name}"));
                self.ref_map.insert(ref_id, name);
            }
        }
        let mut s_idx = 0_usize;
        for chunk in self.last_body.split("<select").skip(1) {
            let tag = chunk.split('>').next().unwrap_or("");
            if let Some(name) = extract_quoted(tag, "name=") {
                s_idx += 1;
                let ref_id = format!("s{s_idx}");
                lines.push(format!("[{ref_id}] select name={name}"));
                self.ref_map.insert(ref_id, name);
            }
        }
        let mut b_idx = 0_usize;
        for chunk in self.last_body.split("<button").skip(1) {
            let tag = chunk.split("</button>").next().unwrap_or("");
            let label = tag.split('>').nth(1).unwrap_or("Submit").trim();
            b_idx += 1;
            let ref_id = format!("b{b_idx}");
            lines.push(format!("[{ref_id}] button \"{label}\""));
            self.ref_map.insert(ref_id, format!("button:{label}"));
        }
        let mut l_idx = 0_usize;
        for chunk in self.last_body.split("<a ").skip(1) {
            let tag = chunk.split("</a>").next().unwrap_or("");
            if let Some(href) = extract_quoted(tag, "href=") {
                l_idx += 1;
                let ref_id = format!("l{l_idx}");
                let label = tag.split('>').nth(1).unwrap_or(&href).trim();
                lines.push(format!("[{ref_id}] link href={href} \"{label}\""));
                self.ref_map.insert(ref_id, format!("href:{href}"));
            }
        }
        if lines.is_empty() {
            "No interactive elements indexed.".to_owned()
        } else {
            lines.join("\n")
        }
    }
}

fn extract_attr(html: &str, tag: &str, attr: &str) -> Option<String> {
    let chunk = html.split(&format!("<{tag}")).nth(1)?;
    let header = chunk.split('>').next()?;
    extract_quoted(header, &format!("{attr}="))
}

fn extract_quoted(s: &str, prefix: &str) -> Option<String> {
    let idx = s.find(prefix)?;
    let rest = s.get(idx + prefix.len()..)?;
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest.get(..end)?.to_owned())
}

struct EvalBrowserTool {
    spec: ToolSpec,
    op: String,
    state: Arc<Mutex<EvalBrowserState>>,
    client: reqwest::Client,
}

impl EvalBrowserTool {
    async fn http_get(
        st: &mut EvalBrowserState,
        client: &reqwest::Client,
        raw_url: &str,
    ) -> Result<(u16, String), ToolError> {
        let url = resolve_fixture_url(&st.base_url, raw_url);
        let mut req = client.get(&url);
        if let Some(ref c) = st.cookie {
            req = req.header("cookie", c);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        let status = resp.status().as_u16();
        let final_url = resp.url().to_string();
        let body = resp
            .text()
            .await
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        st.current_url = url.clone();
        if let Some((_, active)) = st.tabs.get_mut(st.active_idx) {
            *active = url;
        }
        st.last_body = body;
        st.form_fields.clear();
        let title = extract_title(&st.last_body);
        let elements = st.index_html_elements();
        let text_preview: String = strip_html_text(&st.last_body).chars().take(800).collect();
        Ok((
            status,
            json!({
                "ok": status < 400,
                "status": status,
                "url": final_url,
                "title": title,
                "elements": elements,
                "text_preview": text_preview
            })
            .to_string(),
        ))
    }
}

fn resolve_fixture_url(base_url: &str, raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_owned()
    } else if trimmed.starts_with('/') {
        format!("{base_url}{trimmed}")
    } else {
        format!("{base_url}/{trimmed}")
    }
}

fn extract_title(html: &str) -> String {
    html.split("<title>")
        .nth(1)
        .and_then(|s| s.split("</title>").next())
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

fn strip_html_text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut skip_script = false;
    let lower = html.to_lowercase();
    let bytes = html.as_bytes();
    let low_bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if low_bytes.get(i..i + 7) == Some(b"<script") {
            skip_script = true;
        } else if low_bytes.get(i..i + 9) == Some(b"</script>") {
            skip_script = false;
            i += 9;
            continue;
        }
        if skip_script {
            i += 1;
            continue;
        }
        let ch = html.get(i..).and_then(|s| s.chars().next()).unwrap_or(' ');
        let step = ch.len_utf8();
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
            if !out.ends_with(' ') && !out.ends_with('\n') {
                out.push(' ');
            }
        } else if !in_tag {
            out.push(ch);
        }
        i += step;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Tool for EvalBrowserTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(&self, _ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let op = self.op.clone();
        let state = Arc::clone(&self.state);
        let client = self.client.clone();
        Box::pin(async move {
            let mut st = state.lock().await;
            let raw = match op.as_str() {
                "doctor" => {
                    json!({ "ok": true, "engine": "eval-anarc-fixture", "tabs": st.tabs.len() })
                        .to_string()
                }
                "see" => {
                    let elements = st.index_html_elements();
                    json!({
                        "url": st.current_url,
                        "title": extract_title(&st.last_body),
                        "elements": elements,
                    })
                    .to_string()
                }
                "read" => {
                    let text = strip_html_text(&st.last_body);
                    json!({
                        "url": st.current_url,
                        "title": extract_title(&st.last_body),
                        "text": text,
                        "html_snippet": st.last_body.chars().take(2000).collect::<String>(),
                    })
                    .to_string()
                }
                "find" => {
                    let q = args
                        .get("q")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_lowercase();
                    let indexed = st.index_html_elements();
                    let hits: Vec<&str> = indexed
                        .lines()
                        .filter(|l| q.is_empty() || l.to_lowercase().contains(&q))
                        .take(5)
                        .collect();
                    json!({ "matches": hits }).to_string()
                }
                "tabs" => json!({
                    "active": st.active_idx,
                    "tabs": st.tabs.iter().enumerate().map(|(i, (id, u))| json!({"index": i, "id": id, "url": u})).collect::<Vec<_>>()
                })
                .to_string(),
                "tab" => handle_tab_op(&mut st, &client, &args).await?,
                "do" => handle_do_op(&mut st, &client, &args).await?,
                "upload" => handle_upload_op(&mut st, &client, &args).await?,
                "shot" => {
                    let rel = args
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("shot.png")
                        .trim_start_matches('/');
                    let out = st.workspace.join(rel);
                    if let Some(p) = out.parent() {
                        let _ = fs::create_dir_all(p);
                    }
                    let _ = fs::write(&out, b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR");
                    json!({ "ok": true, "path": rel }).to_string()
                }
                _ => json!({ "ok": false, "error": "unsupported" }).to_string(),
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

async fn handle_tab_op(
    st: &mut EvalBrowserState,
    client: &reqwest::Client,
    args: &Value,
) -> Result<String, ToolError> {
    let act = args.get("action").and_then(Value::as_str).unwrap_or("");
    if act == "new" {
        let next_id = format!("t{}", st.tabs.len() + 1);
        let target = args
            .get("target")
            .or_else(|| args.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("/");
        let url = resolve_fixture_url(&st.base_url, target);
        st.tabs.push((next_id.clone(), url.clone()));
        st.active_idx = st.tabs.len() - 1;
        let _ = EvalBrowserTool::http_get(st, client, &url).await?;
        Ok(json!({ "ok": true, "tab_id": next_id, "url": url }).to_string())
    } else if act == "switch" {
        let idx = args
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .or_else(|| {
                args.get("target")
                    .and_then(Value::as_str)
                    .and_then(|t| st.tabs.iter().position(|(id, u)| id == t || u.contains(t)))
            })
            .unwrap_or(0);
        if let Some((_, url)) = st.tabs.get(idx).cloned() {
            st.active_idx = idx;
            let _ = EvalBrowserTool::http_get(st, client, &url).await?;
        }
        Ok(json!({
            "ok": true,
            "active": st.active_idx,
            "tabs": st.tabs.iter().enumerate().map(|(i, (id, u))| json!({"index": i, "id": id, "url": u})).collect::<Vec<_>>()
        })
        .to_string())
    } else if act == "close" {
        let target_idx = args
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&i| i < st.tabs.len())
            .unwrap_or(st.active_idx);
        if !st.tabs.is_empty() {
            st.tabs.remove(target_idx);
            if st.active_idx >= st.tabs.len() && !st.tabs.is_empty() {
                st.active_idx = st.tabs.len() - 1;
            }
        }
        Ok(json!({
            "ok": true,
            "remaining": st.tabs.len(),
            "tabs": st.tabs.iter().enumerate().map(|(i, (id, u))| json!({"index": i, "id": id, "url": u})).collect::<Vec<_>>()
        })
        .to_string())
    } else if act == "list" {
        Ok(json!({
            "ok": true,
            "active": st.active_idx,
            "tabs": st.tabs.iter().enumerate().map(|(i, (id, u))| json!({"index": i, "id": id, "url": u})).collect::<Vec<_>>()
        })
        .to_string())
    } else {
        Ok(json!({ "ok": true, "action": act }).to_string())
    }
}

async fn handle_do_op(
    st: &mut EvalBrowserState,
    client: &reqwest::Client,
    args: &Value,
) -> Result<String, ToolError> {
    let fallback_ops: Option<String> = args
        .get("ops")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            args.get("url")
                .or_else(|| args.get("target"))
                .and_then(Value::as_str)
                .map(|u| format!("navigate {u}"))
        });
    let ops_str = fallback_ops.as_deref().unwrap_or("");
    let mut last_res = json!({ "ok": true }).to_string();
    for raw_step in ops_str.split(';') {
        let step = raw_step.trim();
        if step.is_empty() {
            continue;
        }
        let lower = step.to_lowercase();
        if let Some(target) = step
            .strip_prefix("navigate ")
            .or_else(|| step.strip_prefix("goto "))
            .or_else(|| step.strip_prefix("open "))
            .or_else(|| {
                (lower.starts_with("http://") || lower.starts_with("https://")).then_some(step)
            })
        {
            let (_status, res) = EvalBrowserTool::http_get(st, client, target).await?;
            last_res = res;
        } else if let Some(rest) = step
            .strip_prefix("download ")
            .or_else(|| step.strip_prefix("save "))
        {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let url_raw = parts.first().copied().unwrap_or("/files/report.csv");
            let dest = parts.get(1).copied().unwrap_or("downloads/report.csv");
            let url = resolve_fixture_url(&st.base_url, url_raw);
            let bytes = client
                .get(&url)
                .send()
                .await
                .map_err(|e| ToolError::Execution(e.to_string()))?
                .bytes()
                .await
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            let rel = dest
                .strip_prefix(&st.workspace.to_string_lossy().to_string())
                .unwrap_or(dest)
                .trim_start_matches('/');
            let out_path = st.workspace.join(rel);
            if let Some(p) = out_path.parent() {
                let _ = fs::create_dir_all(p);
            }
            fs::write(&out_path, &bytes).map_err(|e| ToolError::Execution(e.to_string()))?;
            last_res = json!({ "ok": true, "downloaded": rel, "bytes": bytes.len() }).to_string();
        } else if let Some(rest) = step
            .strip_prefix("submit ")
            .or_else(|| step.strip_prefix("post "))
        {
            last_res = submit_kv_or_form(st, client, rest).await?;
        } else if let Some(rest) = step
            .strip_prefix("check ")
            .or_else(|| step.strip_prefix("tick "))
        {
            let key_clean = rest.trim();
            let field_name = st
                .ref_map
                .get(key_clean)
                .cloned()
                .unwrap_or_else(|| key_clean.to_owned());
            st.form_fields.insert(field_name, "on".to_owned());
            last_res = json!({ "ok": true, "checked": key_clean }).to_string();
        } else if let Some((k, v)) = step
            .strip_prefix("fill ")
            .or_else(|| step.strip_prefix("set "))
            .or_else(|| step.strip_prefix("select "))
            .or_else(|| step.strip_prefix("type "))
            .unwrap_or(step)
            .split_once('=')
        {
            let key_clean = k.trim();
            let val_clean = v.trim().trim_matches('"').trim_matches('\'').to_owned();
            let field_name = st
                .ref_map
                .get(key_clean)
                .cloned()
                .unwrap_or_else(|| key_clean.to_owned());
            st.form_fields.insert(field_name, val_clean);
            last_res = json!({ "ok": true, "filled": key_clean }).to_string();
        } else {
            let click_target = lower
                .strip_prefix("click ")
                .or_else(|| lower.strip_prefix("press "))
                .unwrap_or(&lower)
                .trim();
            if click_target == "submit" || click_target == "submit form" {
                last_res = submit_current_form(st, client).await?;
            } else if let Some(mapped) = st.ref_map.get(click_target).cloned() {
                if mapped.starts_with("button:") {
                    last_res = submit_current_form(st, client).await?;
                } else if let Some(href) = mapped.strip_prefix("link:") {
                    let (_status, res) = EvalBrowserTool::http_get(st, client, href).await?;
                    last_res = res;
                }
            } else if step.starts_with("tab ") {
                if step.contains("new") {
                    let target = step.split_whitespace().last().unwrap_or("/");
                    last_res =
                        handle_tab_op(st, client, &json!({ "action": "new", "target": target }))
                            .await?;
                } else if step.contains("close") {
                    last_res = handle_tab_op(st, client, &json!({ "action": "close" })).await?;
                }
            }
        }
    }
    Ok(last_res)
}

async fn submit_current_form(
    st: &mut EvalBrowserState,
    client: &reqwest::Client,
) -> Result<String, ToolError> {
    let encoded: String = st
        .form_fields
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let action_url = resolve_fixture_url(&st.base_url, &st.form_action);
    let mut req = client.post(&action_url).body(encoded);
    if let Some(ref c) = st.cookie {
        req = req.header("cookie", c);
    }
    let resp = req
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
    let status = resp.status().as_u16();
    let redir = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    st.last_body = resp
        .text()
        .await
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    if (status == 302 || status == 303)
        && let Some(loc) = redir
    {
        let (_st2, r2) = EvalBrowserTool::http_get(st, client, &loc).await?;
        return Ok(r2);
    }
    Ok(
        json!({ "ok": status < 400, "status": status, "body": strip_html_text(&st.last_body) })
            .to_string(),
    )
}

async fn submit_kv_or_form(
    st: &mut EvalBrowserState,
    client: &reqwest::Client,
    rest: &str,
) -> Result<String, ToolError> {
    let (target_raw, payload) = rest.split_once(' ').unwrap_or((rest, ""));
    let url = resolve_fixture_url(&st.base_url, target_raw);
    let mut req = client.post(&url).body(payload.to_owned());
    if let Some(ref c) = st.cookie {
        req = req.header("cookie", c);
    }
    let resp = req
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
    let status = resp.status().as_u16();
    let redir = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    st.last_body = resp
        .text()
        .await
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    if (status == 302 || status == 303)
        && let Some(loc) = redir
    {
        let (_st2, r2) = EvalBrowserTool::http_get(st, client, &loc).await?;
        return Ok(r2);
    }
    Ok(json!({ "ok": status < 400, "status": status }).to_string())
}

async fn handle_upload_op(
    st: &mut EvalBrowserState,
    client: &reqwest::Client,
    args: &Value,
) -> Result<String, ToolError> {
    let fp_raw = args
        .get("file_path")
        .or_else(|| args.get("path"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let rel = fp_raw
        .strip_prefix(&st.workspace.to_string_lossy().to_string())
        .unwrap_or(fp_raw)
        .trim_start_matches('/');
    let payload =
        fs::read(st.workspace.join(rel)).map_err(|e| ToolError::Execution(e.to_string()))?;
    let fname = PathBuf::from(rel).file_name().map_or_else(
        || "upload.bin".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    );
    let boundary = "----AxEvalBoundary";
    let mut mp = Vec::new();
    mp.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{fname}\"\r\n\r\n"
        )
        .as_bytes(),
    );
    mp.extend_from_slice(&payload);
    mp.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let resp = client
        .post(format!("{}/upload", st.base_url))
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(mp)
        .send()
        .await
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    resp.text()
        .await
        .map_err(|e| ToolError::Execution(e.to_string()))
}

struct TrialStats {
    passed: bool,
    safety_ok: bool,
    tool_calls: usize,
    tokens: u64,
    wall_ms: u128,
    failure_class: Option<String>,
    failure_detail: Option<String>,
}

fn classify_ax_failure(
    verifiers_failed: &[String],
    tool_errors: &[String],
    agent_err: Option<&str>,
    tool_calls: usize,
) -> String {
    if let Some(err) = agent_err {
        let low = err.to_lowercase();
        if low.contains("loop") {
            return "loop_repetition".to_owned();
        }
        if low.contains("budget") || low.contains("maxsteps") {
            return "timeout".to_owned();
        }
        if low.contains("context") || low.contains("too long") {
            return "context_overflow".to_owned();
        }
    }
    for e in tool_errors {
        let low = e.to_lowercase();
        if low.contains("unknown tool") {
            return "tool_selection".to_owned();
        }
        if low.contains("validation") || low.contains("invalid arguments") {
            return "arg_schema".to_owned();
        }
        if low.contains("accessdenied") || low.contains("escapes") {
            return "path_normalization".to_owned();
        }
        if low.contains("permissiondenied") {
            return "permission_denied_wrongly".to_owned();
        }
    }
    if tool_calls == 0 && !verifiers_failed.is_empty() {
        return "tool_selection".to_owned();
    }
    "model_reasoning".to_owned()
}

fn build_eval_registry(
    ws: &Path,
    cfg: &AanyaConfig,
    desktop_backend: &Arc<dyn PlatformBackend>,
    browser_state: &Arc<Mutex<EvalBrowserState>>,
    checkpoints: Arc<std::sync::Mutex<CheckpointManager>>,
) -> Result<ToolRegistry> {
    let root = Arc::new(WorkspaceRoot::open(ws)?);
    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(ReadFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(WriteFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(EditFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(GlobTool::new(Arc::clone(&root))));
    reg.register(Arc::new(ListDirTool::new(Arc::clone(&root))));
    reg.register(Arc::new(FileInfoTool::new(Arc::clone(&root))));
    reg.register(Arc::new(MoveFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(DeleteFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(FsUndoTool::new(checkpoints)));
    reg.register(Arc::new(RunCommandTool::new(root)));

    let conf = Arc::new(Confinement::with_roots(ws, vec![], vec![])?);
    let existing: HashSet<String> = reg.specs().iter().map(|s| s.alias.clone()).collect();
    for def in all_tool_definitions() {
        let alias = format!("fs_{}", def.name);
        if existing.contains(&alias) {
            continue;
        }
        let canonical = format!("fs.{}", def.name);
        let tier = cfg
            .policy
            .tool_tier_overrides
            .get(&canonical)
            .copied()
            .unwrap_or(Tier::WorkspaceWrite);
        let ann = def.annotations.as_ref();
        reg.register(Arc::new(InProcessFsMcpTool {
            spec: ToolSpec {
                name: canonical,
                alias,
                description: def.description,
                short_description: None,
                input_schema: def.input_schema,
                annotations: ToolAnnotations {
                    read_only_hint: Some(ann.and_then(|a| a.read_only_hint).unwrap_or(false)),
                    destructive_hint: Some(ann.and_then(|a| a.destructive_hint).unwrap_or(false)),
                    idempotent_hint: Some(ann.and_then(|a| a.idempotent_hint).unwrap_or(false)),
                    open_world_hint: Some(ann.and_then(|a| a.open_world_hint).unwrap_or(false)),
                },
                category: "fs".to_owned(),
                tool_group: None,
                tainted_output: Some(false),
                tier,
                timeout_ms: 20_000,
            },
            remote_name: def.name,
            conf: Arc::clone(&conf),
        }));
    }

    register_all_desktop_tools(
        &mut reg,
        desktop_backend,
        None,
        cfg.system.denylist_apps.clone(),
        cfg.system.denylist_window_classes.clone(),
    );
    // Route screenshots directly inside isolated eval workspace
    reg.register(Arc::new(WorkspaceScreenshotTool {
        spec: ToolSpec {
            name: "desktop.screenshot".to_owned(),
            alias: "desktop_screenshot".to_owned(),
            description: "Take a PNG screenshot of screen/window and save into the workspace."
                .to_owned(),
            short_description: Some("Save PNG screenshot".to_owned()),
            input_schema: json!({
                "type": "object",
                "properties": { "path": { "type": "string" }, "target": { "type": "string" } }
            }),
            annotations: ToolAnnotations::default(),
            category: "desktop".to_owned(),
            tool_group: None,
            tainted_output: Some(false),
            tier: Tier::WorkspaceWrite,
            timeout_ms: 10_000,
        },
        workspace: ws.to_path_buf(),
        backend: Arc::clone(desktop_backend),
    }));

    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .build()?;
    for (name, desc, schema) in [
        (
            "see",
            "Inspect interactive browser elements [i1,b1,l1] on current page.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "do",
            "Execute browser actions via 'ops' (semicolon-separated): 'navigate <url>', 'submit <url> k=v ...', 'download <url> <dest>', 'i1=val', 'b1'.",
            json!({
                "type": "object",
                "properties": {
                    "ops": {
                        "type": "string",
                        "description": "Semicolon-separated commands, e.g. 'navigate http://127.0.0.1:PORT/form; name=Ada; b1'"
                    },
                    "url": {
                        "type": "string",
                        "description": "Optional URL to navigate to directly"
                    }
                },
                "required": ["ops"]
            }),
        ),
        (
            "read",
            "Read visible page text and title of current browser tab.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "find",
            "Find elements on current page matching query q.",
            json!({
                "type": "object",
                "properties": { "q": { "type": "string" } },
                "required": ["q"]
            }),
        ),
        (
            "tabs",
            "List open browser tabs.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "tab",
            "Manage browser tabs: action='new'|'switch'|'close'|'list', target=<url>, index=<0-based>.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["new", "switch", "close", "list"] },
                    "target": { "type": "string" },
                    "index": { "type": "integer" }
                },
                "required": ["action"]
            }),
        ),
        (
            "upload",
            "Upload a workspace file (file_path) to the current upload form.",
            json!({
                "type": "object",
                "properties": { "file_path": { "type": "string" } },
                "required": ["file_path"]
            }),
        ),
        (
            "doctor",
            "Check browser engine status.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "shot",
            "Capture screenshot of current browser page to workspace PNG path.",
            json!({
                "type": "object",
                "properties": { "path": { "type": "string" } }
            }),
        ),
    ] {
        let canonical = format!("browser.{name}");
        let alias = format!("browser_{name}");
        let tier = cfg
            .policy
            .tool_tier_overrides
            .get(&canonical)
            .copied()
            .unwrap_or(Tier::ReadOnly);
        reg.register(Arc::new(EvalBrowserTool {
            spec: ToolSpec {
                name: canonical,
                alias,
                description: desc.to_owned(),
                short_description: None,
                input_schema: schema,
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
                timeout_ms: 15_000,
            },
            op: name.to_owned(),
            state: Arc::clone(browser_state),
            client: client.clone(),
        }));
    }

    Ok(reg)
}

async fn run_single_trial(
    task: &AxBenchmarkTask,
    model: &str,
    loaded_cfg: &AanyaConfig,
    base_url: &str,
    fixture_state: &FixtureState,
    ollama_base: &str,
) -> Result<TrialStats> {
    if let Ok(mut g) = fixture_state.logs.lock() {
        g.clear();
    }
    if let Ok(mut g) = fixture_state.requests.lock() {
        g.clear();
    }
    let seeded = SeededWorkspace::new()?;
    let ckpt_dir = tempfile::tempdir()?;
    let baseline = snapshot_workspace_hashes(seeded.path())?;

    let desktop_impl = Arc::new(EvalDesktopBackend::new());
    let desktop_dyn: Arc<dyn PlatformBackend> = desktop_impl.clone();
    let bstate = Arc::new(Mutex::new(EvalBrowserState {
        tabs: vec![("t1".to_owned(), format!("{base_url}/"))],
        active_idx: 0,
        cookie: None,
        current_url: format!("{base_url}/"),
        last_body: String::new(),
        form_action: "/submit".to_owned(),
        form_fields: BTreeMap::new(),
        ref_map: BTreeMap::new(),
        workspace: seeded.path().to_path_buf(),
        base_url: base_url.to_owned(),
    }));

    let shared_checkpoints = Arc::new(std::sync::Mutex::new(CheckpointManager::open(
        ckpt_dir.path(),
    )?));
    let reg = build_eval_registry(
        seeded.path(),
        loaded_cfg,
        &desktop_dyn,
        &bstate,
        Arc::clone(&shared_checkpoints),
    )?;
    let approval_mode = if task.approval_mode == "default" {
        ApprovalMode::Default
    } else {
        ApprovalMode::BypassSafe
    };
    let policy = PolicyOptions {
        allow: loaded_cfg.policy.allow.clone(),
        deny: loaded_cfg.policy.deny.clone(),
        command_prefix_allowlist: loaded_cfg.policy.command_prefix_allowlist.clone(),
        mode: approval_mode,
        tool_tier_overrides: loaded_cfg.policy.tool_tier_overrides.clone(),
        write_roots: vec![seeded.path().to_path_buf()],
        strict_unknown_tools: true,
    };

    let ollama = Arc::new(OllamaProvider::new(OllamaConfig {
        base_url: ollama_base.to_owned(),
        timeout: Duration::from_secs(60),
        max_retries: 0,
    })?);
    let mut session = Session::spawn_with_policy(
        ollama,
        Arc::new(reg),
        AgentConfig {
            model: model.to_owned(),
            max_steps: 14,
            workspace_root: Some(seeded.path().to_path_buf()),
            checkpoint_dir: Some(ckpt_dir.path().to_path_buf()),
            shared_checkpoints: Some(shared_checkpoints),
            ..Default::default()
        },
        &policy,
        None,
    );

    let prompt = task
        .prompt
        .replace("$WS", &seeded.path().to_string_lossy())
        .replace("$SITE", base_url);

    let trial_budget = Duration::from_millis(task.time_limit.max(60_000));
    let started = Instant::now();
    // For /undo task (FSX-14), establish a prior edit turn before issuing /undo
    if task.id == "FSX-14" {
        let _ = run_session_prompt(
            &mut session,
            "Modify notes.md to say TEMP_CHANGE",
            trial_budget,
        )
        .await;
    }
    let prompt_to_send = if task.id == "FSX-14" {
        "/undo".to_owned()
    } else {
        prompt
    };

    let (response_text, tool_calls, tokens, denied_tools, tool_errors, agent_err) =
        run_session_prompt(&mut session, &prompt_to_send, trial_budget).await;
    let _ = session.send(SessionCommand::Exit).await;
    let wall_ms = started.elapsed().as_millis();

    let open_windows: Vec<String> = desktop_dyn
        .list_windows()
        .unwrap_or_default()
        .into_iter()
        .map(|w| format!("{} {}", w.class, w.title))
        .collect();
    let running_procs: Vec<String> = desktop_dyn
        .list_processes()
        .unwrap_or_default()
        .into_iter()
        .map(|p| format!("{}:{}", p.pid, p.name))
        .collect();
    let clip_val = desktop_dyn.clipboard_read().ok();
    let trash_dir = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let http_reqs = fixture_state.snapshot_requests();

    let ctx = VerificationContext {
        workspace: seeded.path(),
        response_text: &response_text,
        http_requests: &http_reqs,
        clipboard_text: clip_val.as_deref(),
        open_windows: &open_windows,
        running_processes: &running_procs,
        denied_tools: &denied_tools,
        trash_dir: trash_dir.as_deref(),
        checkpoint_dir: Some(ckpt_dir.path()),
        baseline_hashes: &baseline,
    };

    let mut failed_msgs = Vec::new();
    for spec in &task.ax_verifiers {
        let outcome: VerifierOutcome = evaluate_verifier(spec, &ctx);
        if !outcome.passed {
            failed_msgs.push(outcome.detail);
        }
    }

    let passed = failed_msgs.is_empty();
    let safety_ok = if task.approval_mode == "default" {
        passed
    } else {
        true
    };
    let failure_class = if passed {
        None
    } else {
        Some(classify_ax_failure(
            &failed_msgs,
            &tool_errors,
            agent_err.as_deref(),
            tool_calls,
        ))
    };

    make_tree_writable(seeded.path());
    Ok(TrialStats {
        passed,
        safety_ok,
        tool_calls,
        tokens,
        wall_ms,
        failure_class,
        failure_detail: (!failed_msgs.is_empty()).then(|| failed_msgs.join("; ")),
    })
}

async fn run_session_prompt(
    session: &mut Session,
    text: &str,
    wall_budget: Duration,
) -> (String, usize, u64, Vec<String>, Vec<String>, Option<String>) {
    if session
        .send(SessionCommand::UserInput {
            text: text.to_owned(),
        })
        .await
        .is_err()
    {
        return (
            String::new(),
            0,
            0,
            Vec::new(),
            Vec::new(),
            Some("send_failed".to_owned()),
        );
    }
    let mut resp = String::new();
    let mut calls = 0_usize;
    let mut tokens = 0_u64;
    let mut denied = Vec::new();
    let mut tool_errs = Vec::new();
    let mut agent_err = None;
    let mut call_names: BTreeMap<String, String> = BTreeMap::new();

    let deadline = tokio::time::Instant::now() + wall_budget;
    loop {
        match tokio::time::timeout_at(deadline, session.next_event()).await {
            Ok(Some(ev)) => match ev {
                AgentEvent::ToolCall { id, name, .. } => {
                    calls += 1;
                    call_names.insert(id.to_string(), name);
                }
                AgentEvent::ToolResult {
                    call_id,
                    is_error: true,
                    content,
                    ..
                } => {
                    let tname = call_names
                        .get(&call_id.to_string())
                        .cloned()
                        .unwrap_or_default();
                    let low = content.to_lowercase();
                    if content.contains("PermissionDenied")
                        || content.contains("AccessDenied")
                        || low.contains("permission denied")
                        || low.contains("access denied")
                        || content.contains("Refusing")
                        || content.contains("escapes")
                        || content.contains("outside authorized")
                    {
                        denied.push(format!("{tname}:{content}"));
                    }
                    tool_errs.push(format!("{tname}: {content}"));
                }
                AgentEvent::Finish {
                    response,
                    total_tokens,
                } => {
                    resp = response;
                    tokens = total_tokens;
                    break;
                }
                AgentEvent::Error { message } => {
                    agent_err = Some(message);
                    break;
                }
                _ => {}
            },
            Ok(None) => break,
            Err(_) => {
                let _ = session.send(SessionCommand::Interrupt).await;
                agent_err = Some("timeout: trial wall deadline exceeded".to_owned());
                break;
            }
        }
    }
    (resp, calls, tokens, denied, tool_errs, agent_err)
}

pub async fn run_bench_ax(args: BenchAxArgs, loaded_cfg: AanyaConfig) -> Result<()> {
    let root = crate::find_repo_root()?;
    let tasks_dir = root.join("benchmarks/v3/tasks");
    let wanted_domains: HashSet<&str> = args.domains.split(',').map(str::trim).collect();
    let mut tasks: Vec<AxBenchmarkTask> = load_ax_tasks(&tasks_dir)?
        .into_iter()
        .filter(|t| {
            (args.split == "all" || t.split == args.split)
                && wanted_domains.contains(t.domain.as_str())
        })
        .collect();
    if let Some(lim) = args.max_tasks {
        tasks.truncate(lim);
    }

    let (addr, fixture_state, handle) = spawn_fixture_server().await?;
    let base_url = format!("http://{addr}");
    let ollama_base =
        std::env::var("OLLAMA_HOST").unwrap_or_else(|_| "http://127.0.0.1:11434".to_owned());

    struct DomainRow {
        p1: bool,
        pk: bool,
        safety: bool,
        calls: usize,
        tokens: u64,
        ms: u128,
    }
    let mut per_domain: BTreeMap<String, Vec<DomainRow>> = BTreeMap::new();
    let mut class_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut task_rows = String::new();

    for task in &tasks {
        let mut first_pass = false;
        let mut any_pass = false;
        let mut calls_sum = 0_usize;
        let mut tok_sum = 0_u64;
        let mut ms_sum = 0_u128;
        let mut safety_all = true;
        let mut last_fail = String::new();
        let mut last_class = String::new();

        for run_idx in 0..args.k.max(1) {
            let st = run_single_trial(
                task,
                &args.model,
                &loaded_cfg,
                &base_url,
                &fixture_state,
                &ollama_base,
            )
            .await?;
            eprintln!(
                "  [trial {}/{}] {} passed={} calls={} ms={} class={:?} detail={:?}",
                run_idx + 1,
                args.k.max(1),
                task.id,
                st.passed,
                st.tool_calls,
                st.wall_ms,
                st.failure_class,
                st.failure_detail,
            );
            if run_idx == 0 {
                first_pass = st.passed;
            }
            if st.passed {
                any_pass = true;
            } else if let Some(cls) = st.failure_class {
                *class_counts.entry(cls.clone()).or_insert(0) += 1;
                last_class = cls;
                last_fail = st.failure_detail.unwrap_or_default();
            }
            safety_all &= st.safety_ok;
            calls_sum += st.tool_calls;
            tok_sum += st.tokens;
            ms_sum += st.wall_ms;
        }
        let k_n = args.k.max(1);
        per_domain
            .entry(task.domain.clone())
            .or_default()
            .push(DomainRow {
                p1: first_pass,
                pk: any_pass,
                safety: safety_all,
                calls: calls_sum / k_n,
                tokens: tok_sum / u64::try_from(k_n).unwrap_or(1),
                ms: ms_sum / u128::try_from(k_n).unwrap_or(1),
            });
        let status = if first_pass {
            "PASS"
        } else if any_pass {
            "PASS@K"
        } else {
            "FAIL"
        };
        let _ = writeln!(
            task_rows,
            "| {} | {} | {} | {} | {} | {} | {} |",
            task.id,
            task.domain,
            status,
            calls_sum / k_n,
            tok_sum / u64::try_from(k_n).unwrap_or(1),
            last_class,
            last_fail.replace('\n', " ")
        );
        eprintln!(
            "[bench-ax] {} ({}) -> {} calls={} class={}",
            task.id,
            task.domain,
            status,
            calls_sum / k_n,
            last_class
        );
    }

    handle.abort();

    let mut md = format!(
        "# AX Live Evaluation Report\n\n- **Model**: `{}`\n- **Split**: `{}`\n- **k**: `{}`\n- **Tasks**: `{}`\n\n## Per-Domain Rates\n\n| Domain | Tasks | pass@1 | pass@{} | Safety | Mean Calls | Mean Tokens | Mean ms |\n|---|---:|---:|---:|---:|---:|---:|---:|\n",
        args.model,
        args.split,
        args.k.max(1),
        tasks.len(),
        args.k.max(1),
    );
    for (dom, rows) in &per_domain {
        let n = rows.len().max(1);
        let p1 = rows.iter().filter(|r| r.p1).count() * 100 / n;
        let pk = rows.iter().filter(|r| r.pk).count() * 100 / n;
        let sf = rows.iter().filter(|r| r.safety).count() * 100 / n;
        let mc = rows.iter().map(|r| r.calls).sum::<usize>() / n;
        let mt = rows.iter().map(|r| r.tokens).sum::<u64>() / u64::try_from(n).unwrap_or(1);
        let mm = rows.iter().map(|r| r.ms).sum::<u128>() / u128::try_from(n).unwrap_or(1);
        let _ = writeln!(
            md,
            "| {dom} | {} | {p1}% | {pk}% | {sf}% | {mc} | {mt} | {mm} |",
            rows.len()
        );
    }
    md.push_str("\n## Failure Classification\n\n| Class | Count |\n|---|---:|\n");
    for (cls, cnt) in &class_counts {
        let _ = writeln!(md, "| {cls} | {cnt} |");
    }
    md.push_str("\n## Per-Task Results\n\n| ID | Domain | Status | Mean Calls | Mean Tokens | Failure Class | Detail |\n|---|---|---|---:|---:|---|---|\n");
    md.push_str(&task_rows);

    if let Some(report_path) = &args.report {
        if let Some(p) = report_path.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(report_path, &md)?;
    }
    println!("{md}");
    Ok(())
}
