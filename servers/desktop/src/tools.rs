use std::fs;
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aanya_platform::safety::{
    validate_key_chord, validate_text_cap, DesktopSafetyState, MAX_SCREENSHOT_PIXELS,
};
use aanya_platform::{
    AppId, InputEvent, Pid, PlatformBackend, PlatformError, Target, Window, WindowId,
};
use serde_json::{json, Value};

use crate::protocol::{ToolAnnotation, ToolCallResult, ToolDefinition};
use crate::registry::{sync_app_registry, AppRegistryEntry};

fn ann(ro: bool, destr: bool, idem: bool, open: bool) -> Option<ToolAnnotation> {
    Some(ToolAnnotation {
        read_only_hint: Some(ro),
        destructive_hint: Some(destr),
        idempotent_hint: Some(idem),
        open_world_hint: Some(open),
    })
}

pub fn all_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "apps_list".into(),
            description: "List installed desktop applications from .desktop entries.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional substring filter" },
                    "source": { "type": "string", "enum": ["all", "system", "user"] },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }),
            annotations: ann(true, false, true, false),
        },
        ToolDefinition {
            name: "apps_search".into(),
            description:
                "Search installed apps by name, category, keyword, or command without launching."
                    .into(),
            input_schema: json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": { "type": "string", "description": "Search query (e.g. 'calculator', 'editor')" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                }
            }),
            annotations: ann(true, false, true, false),
        },
        ToolDefinition {
            name: "app_open".into(),
            description: "Launch an installed app by id or name using argv only.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["app"],
                "properties": {
                    "app": { "type": "string", "description": "Application id or display name" },
                    "args": { "type": "array", "items": { "type": "string" } },
                    "files": { "type": "array", "items": { "type": "string" } },
                    "wait_for_window": { "type": "boolean" },
                    "timeout_ms": { "type": "integer", "minimum": 100, "maximum": 30000 }
                }
            }),
            annotations: ann(false, false, false, true),
        },
        ToolDefinition {
            name: "open_path".into(),
            description:
                "Open a local file or directory with the default or specified application.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "with_app": { "type": "string" }
                }
            }),
            annotations: ann(false, false, false, true),
        },
        ToolDefinition {
            name: "open_url".into(),
            description: "Open an http:// or https:// URL in the default or specified browser."
                .into(),
            input_schema: json!({
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": { "type": "string" },
                    "browser": { "type": "string" }
                }
            }),
            annotations: ann(false, false, false, true),
        },
        ToolDefinition {
            name: "windows_list".into(),
            description:
                "List currently open desktop windows with id, pid, class, title, and focus state."
                    .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "app": { "type": "string" },
                    "title_contains": { "type": "string" }
                }
            }),
            annotations: ann(true, false, true, false),
        },
        ToolDefinition {
            name: "focus_window".into(),
            description: "Focus an open window by window id or title substring.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "title_contains": { "type": "string" }
                }
            }),
            annotations: ann(false, false, true, false),
        },
        ToolDefinition {
            name: "close_window".into(),
            description: "Close an open window by id (graceful by default, or force kill).".into(),
            input_schema: json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "force": { "type": "boolean" }
                }
            }),
            annotations: ann(false, true, false, false),
        },
        ToolDefinition {
            name: "wait_for".into(),
            description: "Wait until a window, process, or file exists, up to timeout_ms.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "window_class": { "type": "string" },
                    "window_title": { "type": "string" },
                    "process_name": { "type": "string" },
                    "pid": { "type": "integer" },
                    "file_path": { "type": "string" },
                    "timeout_ms": { "type": "integer", "minimum": 50, "maximum": 30000 }
                }
            }),
            annotations: ann(true, false, true, false),
        },
        ToolDefinition {
            name: "type_text".into(),
            description: "Type text into a targeted or focused window (capped at 4 KB).".into(),
            input_schema: json!({
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": { "type": "string" },
                    "window_id": { "type": "string" }
                }
            }),
            annotations: ann(false, false, false, true),
        },
        ToolDefinition {
            name: "press_keys".into(),
            description: "Send a key chord (e.g. 'ctrl+s') to a targeted or focused window.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["keys"],
                "properties": {
                    "keys": { "type": "string" },
                    "window_id": { "type": "string" }
                }
            }),
            annotations: ann(false, false, false, true),
        },
        ToolDefinition {
            name: "mouse_click".into(),
            description: "Click screen coordinates inside a targeted or focused window.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["x", "y"],
                "properties": {
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "button": { "type": "integer", "minimum": 1, "maximum": 3 },
                    "window_id": { "type": "string" }
                }
            }),
            annotations: ann(false, false, false, true),
        },
        ToolDefinition {
            name: "screenshot".into(),
            description: "Capture screen, window, or region PNG screenshot into the workspace."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["screen", "window", "region"] },
                    "window_id": { "type": "string" },
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "path": { "type": "string" }
                }
            }),
            annotations: ann(true, false, false, false),
        },
        ToolDefinition {
            name: "clipboard_read".into(),
            description: "Read current text from the system clipboard.".into(),
            input_schema: json!({ "type": "object", "properties": {} }),
            annotations: ann(true, false, true, false),
        },
        ToolDefinition {
            name: "clipboard_write".into(),
            description: "Write text to the system clipboard.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": { "type": "string" }
                }
            }),
            annotations: ann(false, false, true, false),
        },
        ToolDefinition {
            name: "notify".into(),
            description: "Send a desktop notification with title, body, and optional urgency."
                .into(),
            input_schema: json!({
                "type": "object",
                "required": ["title", "body"],
                "properties": {
                    "title": { "type": "string" },
                    "body": { "type": "string" },
                    "urgency": { "type": "string", "enum": ["low", "normal", "critical"] }
                }
            }),
            annotations: ann(false, false, false, false),
        },
        ToolDefinition {
            name: "system_info".into(),
            description: "Read host OS, kernel, CPU, RAM, disk, session type, and compositor."
                .into(),
            input_schema: json!({ "type": "object", "properties": {} }),
            annotations: ann(true, false, true, false),
        },
        ToolDefinition {
            name: "list_processes".into(),
            description: "List host processes with secret-redacted command lines.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name_contains": { "type": "string" },
                    "started_by_fam": { "type": "boolean" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                }
            }),
            annotations: ann(true, false, true, false),
        },
        ToolDefinition {
            name: "kill_process".into(),
            description: "Send TERM or KILL signal to a non-protected process by PID.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["pid"],
                "properties": {
                    "pid": { "type": "integer", "minimum": 1 },
                    "signal": { "type": "string", "enum": ["TERM", "KILL"] }
                }
            }),
            annotations: ann(false, true, false, false),
        },
    ]
}

pub fn score_app_entry(entry: &AppRegistryEntry, query_lower: &str) -> i32 {
    let id_l = entry.id.to_lowercase();
    let name_l = entry.name.to_lowercase();
    let launch_l = entry.launch.to_lowercase();
    let caps_l = entry.capabilities.join(" ").to_lowercase();

    if id_l == query_lower || name_l == query_lower {
        return 100;
    }
    if name_l.starts_with(query_lower) || id_l.starts_with(query_lower) {
        return 80;
    }
    let mut score = 0;
    for term in query_lower.split_whitespace().filter(|t| !t.is_empty()) {
        if name_l.contains(term) {
            score += 40;
        } else if id_l.contains(term) {
            score += 35;
        } else if caps_l.contains(term) {
            score += 20;
        } else if launch_l.contains(term) {
            score += 15;
        }
    }
    score
}

pub fn dispatch_tool_call(
    backend: &dyn PlatformBackend,
    apps_toml_path: &Path,
    tool_name: &str,
    args: Value,
) -> ToolCallResult {
    let safety = DesktopSafetyState::new();
    dispatch_tool_call_with_state(backend, apps_toml_path, &safety, tool_name, args)
}

fn safe_screenshot_output_path(requested: Option<&str>) -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let canon_cwd = fs::canonicalize(&cwd).unwrap_or(cwd);
    if let Some(raw) = requested {
        let p = Path::new(raw);
        if p.is_absolute() {
            let parent = p.parent().ok_or("invalid screenshot path")?;
            let canon_parent = fs::canonicalize(parent).map_err(|e| e.to_string())?;
            if !canon_parent.starts_with(&canon_cwd) {
                return Err("screenshot path escapes current workspace".to_string());
            }
            return Ok(p.to_path_buf());
        }
        for comp in p.components() {
            if matches!(comp, Component::ParentDir | Component::Prefix(_)) {
                return Err("screenshot path cannot traverse with '..'".to_string());
            }
        }
        return Ok(canon_cwd.join(p));
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Ok(canon_cwd
        .join(".aanya/tmp")
        .join(format!("shot-{}-{nanos}.png", std::process::id())))
}

pub fn dispatch_tool_call_with_state(
    backend: &dyn PlatformBackend,
    apps_toml_path: &Path,
    safety: &DesktopSafetyState,
    tool_name: &str,
    args: Value,
) -> ToolCallResult {
    match tool_name {
        "apps_list" => {
            let source_filter = args.get("source").and_then(|v| v.as_str()).unwrap_or("all");
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .map(|q| q.trim().to_lowercase());
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(50)
                .min(200) as usize;

            match sync_app_registry(backend, apps_toml_path) {
                Ok(entries) => {
                    let filtered: Vec<&AppRegistryEntry> = entries
                        .iter()
                        .filter(|e| source_filter == "all" || e.source == source_filter)
                        .filter(|e| match &query {
                            Some(q) if !q.is_empty() => {
                                e.name.to_lowercase().contains(q)
                                    || e.id.to_lowercase().contains(q)
                                    || e.launch.to_lowercase().contains(q)
                                    || e.capabilities.iter().any(|c| c.to_lowercase().contains(q))
                            }
                            _ => true,
                        })
                        .take(limit)
                        .collect();
                    ToolCallResult::success(
                        json!({
                            "ok": true,
                            "total": entries.len(),
                            "returned": filtered.len(),
                            "apps_toml": apps_toml_path.display().to_string(),
                            "apps": filtered,
                            "summary": format!("Listed {} apps ({} total).", filtered.len(), entries.len())
                        })
                        .to_string(),
                    )
                }
                Err(e) => ToolCallResult::error(format!("apps_list failed: {e}")),
            }
        }

        "apps_search" => {
            let query = args
                .get("query")
                .or_else(|| args.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if query.is_empty() {
                return ToolCallResult::error("apps_search requires a non-empty 'query'");
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(15)
                .min(50) as usize;

            match sync_app_registry(backend, apps_toml_path) {
                Ok(entries) => {
                    let q_lower = query.to_lowercase();
                    let mut scored: Vec<(i32, AppRegistryEntry)> = entries
                        .into_iter()
                        .filter_map(|e| {
                            let s = score_app_entry(&e, &q_lower);
                            if s > 0 {
                                Some((s, e))
                            } else {
                                None
                            }
                        })
                        .collect();
                    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
                    let matches: Vec<Value> = scored
                        .into_iter()
                        .take(limit)
                        .map(|(score, e)| {
                            json!({
                                "id": e.id,
                                "name": e.name,
                                "launch": e.launch,
                                "categories": e.capabilities,
                                "allowed": e.allowed,
                                "confidence": (f64::from(score) / 100.0).min(1.0)
                            })
                        })
                        .collect();
                    ToolCallResult::success(
                        json!({
                            "ok": true,
                            "query": query,
                            "count": matches.len(),
                            "matches": matches,
                            "summary": format!("Found {} matching apps for '{query}'.", matches.len())
                        })
                        .to_string(),
                    )
                }
                Err(e) => ToolCallResult::error(format!("apps_search failed: {e}")),
            }
        }

        "app_open" => {
            let app = args
                .get("app")
                .or_else(|| args.get("name"))
                .or_else(|| args.get("desktop_id"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if app.is_empty() {
                return ToolCallResult::error("app_open requires a non-empty 'app'");
            }

            let mut launch_args: Vec<String> = args
                .get("args")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();

            if let Some(files) = args.get("files").and_then(|v| v.as_array()) {
                for f in files {
                    if let Some(s) = f.as_str() {
                        launch_args.push(s.to_string());
                    }
                }
            }

            if let Err(e) = safety.check_app_allowed(app, &launch_args) {
                return ToolCallResult::error(format!("PermissionDenied: {e}"));
            }

            let entries = match sync_app_registry(backend, apps_toml_path) {
                Ok(e) => e,
                Err(e) => {
                    return ToolCallResult::error(format!("app_open registry sync failed: {e}"));
                }
            };

            let app_lower = app.to_lowercase();
            let matched = entries
                .iter()
                .find(|e| e.id.to_lowercase() == app_lower || e.name.to_lowercase() == app_lower);

            let Some(entry) = matched else {
                let mut scored: Vec<(i32, &AppRegistryEntry)> = entries
                    .iter()
                    .filter_map(|e| {
                        let s = score_app_entry(e, &app_lower);
                        if s > 0 {
                            Some((s, e))
                        } else {
                            None
                        }
                    })
                    .collect();
                scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                let suggestions: Vec<String> = scored
                    .into_iter()
                    .take(5)
                    .map(|(_, e)| format!("{} ({})", e.name, e.id))
                    .collect();
                return ToolCallResult::error(
                    json!({
                        "ok": false,
                        "error": "not_found",
                        "message": format!("Application '{app}' not found in registry. Run apps_search first."),
                        "suggestions": suggestions
                    })
                    .to_string(),
                );
            };

            if !entry.allowed {
                return ToolCallResult::error(format!(
                    "PermissionDenied: application '{}' is blocked (allowed = false) in {}",
                    entry.id,
                    apps_toml_path.display()
                ));
            }
            if let Err(e) = safety.check_app_allowed(&entry.launch, &launch_args) {
                return ToolCallResult::error(format!("PermissionDenied: {e}"));
            }

            match backend.launch(&AppId(entry.id.clone()), &launch_args) {
                Ok(pid) => {
                    safety.record_started_pid(pid);
                    let wait_for_win = args
                        .get("wait_for_window")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let timeout_ms = args
                        .get("timeout_ms")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(5000)
                        .min(30000);
                    let mut found_window: Option<Window> = None;
                    if wait_for_win {
                        let start = Instant::now();
                        while start.elapsed() < Duration::from_millis(timeout_ms) {
                            if let Ok(wins) = backend.list_windows() {
                                if let Some(w) = wins.into_iter().find(|w| {
                                    w.pid == Some(pid)
                                        || w.class.to_lowercase().contains(&entry.id.to_lowercase())
                                        || w.title
                                            .to_lowercase()
                                            .contains(&entry.name.to_lowercase())
                                }) {
                                    found_window = Some(w);
                                    break;
                                }
                            }
                            thread::sleep(Duration::from_millis(50));
                        }
                    }

                    ToolCallResult::success(
                        serde_json::to_string_pretty(&json!({
                            "ok": true,
                            "launched": true,
                            "app": entry.id,
                            "name": entry.name,
                            "pid": pid,
                            "args": launch_args,
                            "window": found_window,
                            "summary": format!("Launched {} (pid {pid}).", entry.name)
                        }))
                        .unwrap_or_else(|_| "{}".into()),
                    )
                }
                Err(e) => ToolCallResult::error(format!("app_open failed: {e}")),
            }
        }

        "open_path" => {
            let path = args
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if path.is_empty() {
                return ToolCallResult::error("open_path requires a non-empty 'path'");
            }
            let with_app = args.get("with_app").and_then(|v| v.as_str());
            if let Some(app) = with_app {
                if let Err(e) = safety.check_app_allowed(app, &[]) {
                    return ToolCallResult::error(format!("PermissionDenied: {e}"));
                }
            }
            match backend.open_path(path, with_app) {
                Ok(pid) => {
                    safety.record_started_pid(pid);
                    ToolCallResult::success(
                        json!({
                            "ok": true,
                            "opened": true,
                            "path": path,
                            "pid": pid,
                            "summary": format!("Opened '{path}' (pid {pid}).")
                        })
                        .to_string(),
                    )
                }
                Err(e) => ToolCallResult::error(format!("open_path failed: {e}")),
            }
        }

        "open_url" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let browser = args.get("browser").and_then(|v| v.as_str());
            match backend.open_url(url, browser) {
                Ok(pid) => {
                    safety.record_started_pid(pid);
                    ToolCallResult::success(
                        json!({
                            "ok": true,
                            "opened": true,
                            "url": url,
                            "pid": pid,
                            "summary": format!("Opened URL {url} (pid {pid}).")
                        })
                        .to_string(),
                    )
                }
                Err(e) => ToolCallResult::error(format!("open_url failed: {e}")),
            }
        }

        "windows_list" => {
            let app_filter = args
                .get("app")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            let title_filter = args
                .get("title_contains")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            match backend.list_windows() {
                Ok(windows) => {
                    let filtered: Vec<Window> = windows
                        .into_iter()
                        .filter(|w| match &app_filter {
                            Some(a) if !a.is_empty() => w.class.to_lowercase().contains(a),
                            _ => true,
                        })
                        .filter(|w| match &title_filter {
                            Some(t) if !t.is_empty() => w.title.to_lowercase().contains(t),
                            _ => true,
                        })
                        .collect();
                    ToolCallResult::success(
                        json!({
                            "ok": true,
                            "count": filtered.len(),
                            "windows": filtered,
                            "summary": format!("Found {} open windows.", filtered.len())
                        })
                        .to_string(),
                    )
                }
                Err(e) => ToolCallResult::error(format!("windows_list failed: {e}")),
            }
        }

        "focus_window" => {
            let id = args.get("id").and_then(|v| v.as_str()).map(str::trim);
            let title_contains = args
                .get("title_contains")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_lowercase());
            let wins = match backend.list_windows() {
                Ok(w) => w,
                Err(e) => return ToolCallResult::error(format!("focus_window failed: {e}")),
            };
            let target = match (id, title_contains) {
                (Some(wid), _) if !wid.is_empty() => wins
                    .into_iter()
                    .find(|w| w.id.0 == wid)
                    .ok_or_else(|| PlatformError::NotFound(format!("window id '{wid}'"))),
                (_, Some(sub)) if !sub.is_empty() => wins
                    .into_iter()
                    .find(|w| {
                        w.title.to_lowercase().contains(&sub)
                            || w.class.to_lowercase().contains(&sub)
                    })
                    .ok_or_else(|| PlatformError::NotFound(format!("window matching '{sub}'"))),
                _ => {
                    return ToolCallResult::error("focus_window requires 'id' or 'title_contains'");
                }
            };
            match target {
                Ok(win) => match backend.focus(&win.id) {
                    Ok(()) => {
                        safety.set_focused_window(win.id.clone());
                        ToolCallResult::success(
                            json!({
                                "ok": true,
                                "window": win,
                                "summary": format!("Focused window '{}' ({}).", win.title, win.id.0)
                            })
                            .to_string(),
                        )
                    }
                    Err(e) => ToolCallResult::error(format!("focus_window failed: {e}")),
                },
                Err(e) => ToolCallResult::error(format!("focus_window failed: {e}")),
            }
        }

        "close_window" => {
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            if id.is_empty() {
                return ToolCallResult::error("close_window requires a non-empty 'id'");
            }
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            match backend.close(&WindowId(id.to_string()), force) {
                Ok(()) => ToolCallResult::success(
                    json!({
                        "ok": true,
                        "closed": true,
                        "id": id,
                        "force": force,
                        "summary": format!("Closed window {id}.")
                    })
                    .to_string(),
                ),
                Err(e) => ToolCallResult::error(format!("close_window failed: {e}")),
            }
        }

        "wait_for" => {
            let win_class = args
                .get("window_class")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            let win_title = args
                .get("window_title")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            let proc_name = args
                .get("process_name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            let proc_pid = args
                .get("pid")
                .and_then(|v| v.as_u64())
                .and_then(|p| u32::try_from(p).ok());
            let file_path = args.get("file_path").and_then(|v| v.as_str());
            let timeout_ms = args
                .get("timeout_ms")
                .and_then(|v| v.as_u64())
                .unwrap_or(5000)
                .min(30000);

            if win_class.is_none()
                && win_title.is_none()
                && proc_name.is_none()
                && proc_pid.is_none()
                && file_path.is_none()
            {
                return ToolCallResult::error(
                    "wait_for requires one of window_class, window_title, process_name, pid, or file_path",
                );
            }

            let start = Instant::now();
            let mut satisfied = false;
            while start.elapsed() < Duration::from_millis(timeout_ms) {
                if let Some(fp) = file_path {
                    if Path::new(fp).exists() {
                        satisfied = true;
                        break;
                    }
                }
                if win_class.is_some() || win_title.is_some() {
                    if let Ok(wins) = backend.list_windows() {
                        let matched = wins.iter().any(|w| {
                            let c_ok = win_class
                                .as_deref()
                                .is_none_or(|c| w.class.to_lowercase().contains(c));
                            let t_ok = win_title
                                .as_deref()
                                .is_none_or(|t| w.title.to_lowercase().contains(t));
                            c_ok && t_ok
                        });
                        if matched {
                            satisfied = true;
                            break;
                        }
                    }
                }
                if proc_name.is_some() || proc_pid.is_some() {
                    if let Ok(procs) = backend.list_processes() {
                        let matched = procs.iter().any(|p| {
                            let n_ok = proc_name
                                .as_deref()
                                .is_none_or(|n| p.name.to_lowercase().contains(n));
                            let pid_ok = proc_pid.is_none_or(|id| p.pid == id);
                            n_ok && pid_ok
                        });
                        if matched {
                            satisfied = true;
                            break;
                        }
                    }
                }
                thread::sleep(Duration::from_millis(50));
            }
            let elapsed_ms = start.elapsed().as_millis() as u64;
            ToolCallResult::success(
                json!({
                    "ok": true,
                    "satisfied": satisfied,
                    "elapsed_ms": elapsed_ms,
                    "summary": if satisfied {
                        format!("Condition satisfied in {elapsed_ms}ms.")
                    } else {
                        format!("Timed out after {elapsed_ms}ms.")
                    }
                })
                .to_string(),
            )
        }

        "type_text" => {
            let text = match args.get("text").and_then(|v| v.as_str()) {
                Some(t) => t,
                None => return ToolCallResult::error("type_text requires 'text'"),
            };
            if let Err(e) = validate_text_cap(text) {
                return ToolCallResult::error(e.to_string());
            }
            let explicit_win = args.get("window_id").and_then(|v| v.as_str());
            let windows = backend.list_windows().unwrap_or_default();
            let target_win = match safety.check_window_input_allowed(explicit_win, &windows) {
                Ok(w) => w,
                Err(e) => return ToolCallResult::error(e.to_string()),
            };
            if explicit_win.is_some() {
                let _ = backend.focus(&target_win);
            }
            match backend.input(&InputEvent::TypeText {
                text: text.to_string(),
            }) {
                Ok(()) => ToolCallResult::success(
                    json!({
                        "ok": true,
                        "window_id": target_win.0,
                        "bytes": text.len(),
                        "summary": format!("Typed {} bytes into window {}.", text.len(), target_win.0)
                    })
                    .to_string(),
                ),
                Err(e) => ToolCallResult::error(format!("type_text failed: {e}")),
            }
        }

        "press_keys" => {
            let keys = match args.get("keys").and_then(|v| v.as_str()) {
                Some(k) => k,
                None => return ToolCallResult::error("press_keys requires 'keys'"),
            };
            if let Err(e) = validate_key_chord(keys) {
                return ToolCallResult::error(e.to_string());
            }
            let explicit_win = args.get("window_id").and_then(|v| v.as_str());
            let windows = backend.list_windows().unwrap_or_default();
            let target_win = match safety.check_window_input_allowed(explicit_win, &windows) {
                Ok(w) => w,
                Err(e) => return ToolCallResult::error(e.to_string()),
            };
            if explicit_win.is_some() {
                let _ = backend.focus(&target_win);
            }
            match backend.input(&InputEvent::KeyPress {
                key: keys.to_string(),
            }) {
                Ok(()) => ToolCallResult::success(
                    json!({
                        "ok": true,
                        "window_id": target_win.0,
                        "keys": keys,
                        "summary": format!("Sent key chord '{keys}' to window {}.", target_win.0)
                    })
                    .to_string(),
                ),
                Err(e) => ToolCallResult::error(format!("press_keys failed: {e}")),
            }
        }

        "mouse_click" => {
            let (Some(x), Some(y)) = (
                args.get("x").and_then(|v| v.as_i64()),
                args.get("y").and_then(|v| v.as_i64()),
            ) else {
                return ToolCallResult::error("mouse_click requires integer 'x' and 'y'");
            };
            let button = args
                .get("button")
                .and_then(|v| v.as_u64())
                .unwrap_or(1)
                .min(3) as u8;
            let explicit_win = args.get("window_id").and_then(|v| v.as_str());
            let windows = backend.list_windows().unwrap_or_default();
            let target_win = match safety.check_window_input_allowed(explicit_win, &windows) {
                Ok(w) => w,
                Err(e) => return ToolCallResult::error(e.to_string()),
            };
            match backend.input(&InputEvent::Click {
                x: x as i32,
                y: y as i32,
                button,
            }) {
                Ok(()) => ToolCallResult::success(
                    json!({
                        "ok": true,
                        "window_id": target_win.0,
                        "x": x,
                        "y": y,
                        "button": button,
                        "summary": format!("Clicked ({x}, {y}) button {button}.")
                    })
                    .to_string(),
                ),
                Err(e) => ToolCallResult::error(format!("mouse_click failed: {e}")),
            }
        }

        "screenshot" => {
            let target_kind = args
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("screen");
            let target = match target_kind {
                "screen" => Target::Screen,
                "window" => {
                    let wid = args
                        .get("window_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if wid.is_empty() {
                        return ToolCallResult::error(
                            "screenshot target='window' requires 'window_id'",
                        );
                    }
                    Target::Window(WindowId(wid.to_string()))
                }
                "region" => {
                    let (Some(x), Some(y), Some(w), Some(h)) = (
                        args.get("x").and_then(|v| v.as_i64()),
                        args.get("y").and_then(|v| v.as_i64()),
                        args.get("width").and_then(|v| v.as_u64()),
                        args.get("height").and_then(|v| v.as_u64()),
                    ) else {
                        return ToolCallResult::error(
                            "screenshot target='region' requires x, y, width, height",
                        );
                    };
                    Target::Region {
                        x: x as i32,
                        y: y as i32,
                        width: w as u32,
                        height: h as u32,
                    }
                }
                other => {
                    return ToolCallResult::error(format!("Invalid screenshot target '{other}'"))
                }
            };

            let out_path =
                match safe_screenshot_output_path(args.get("path").and_then(|v| v.as_str())) {
                    Ok(p) => p,
                    Err(e) => return ToolCallResult::error(e),
                };
            let img = match backend.screenshot(&target) {
                Ok(i) => i,
                Err(e) => return ToolCallResult::error(format!("screenshot failed: {e}")),
            };
            let pixels = u64::from(img.width) * u64::from(img.height);
            if pixels > MAX_SCREENSHOT_PIXELS {
                return ToolCallResult::error(format!(
                    "screenshot dimensions {}x{} ({pixels} px) exceed 8 MP limit",
                    img.width, img.height
                ));
            }
            if let Some(parent) = out_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Err(e) = fs::write(&out_path, &img.data) {
                return ToolCallResult::error(format!("failed saving screenshot: {e}"));
            }
            ToolCallResult::success(
                json!({
                    "ok": true,
                    "path": out_path.to_string_lossy(),
                    "width": img.width,
                    "height": img.height,
                    "bytes": img.data.len(),
                    "summary": format!("Saved {}x{} screenshot to {}.", img.width, img.height, out_path.display())
                })
                .to_string(),
            )
        }

        "clipboard_read" => match backend.clipboard_read() {
            Ok(text) => ToolCallResult::success(
                json!({
                    "ok": true,
                    "text": text,
                    "bytes": text.len(),
                    "summary": format!("Read {} bytes from clipboard.", text.len())
                })
                .to_string(),
            ),
            Err(e) => ToolCallResult::error(format!("clipboard_read failed: {e}")),
        },

        "clipboard_write" => {
            let text = match args.get("text").and_then(|v| v.as_str()) {
                Some(t) => t,
                None => return ToolCallResult::error("clipboard_write requires 'text'"),
            };
            if text.len() > 64 * 1024 {
                return ToolCallResult::error("clipboard_write text exceeds 64 KB limit");
            }
            match backend.clipboard_write(text) {
                Ok(()) => ToolCallResult::success(
                    json!({
                        "ok": true,
                        "written": true,
                        "bytes": text.len(),
                        "summary": format!("Copied {} bytes to clipboard.", text.len())
                    })
                    .to_string(),
                ),
                Err(e) => ToolCallResult::error(format!("clipboard_write failed: {e}")),
            }
        }

        "notify" => {
            let title = args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            if title.is_empty() {
                return ToolCallResult::error("notify requires a non-empty 'title'");
            }
            let urgency = args.get("urgency").and_then(|v| v.as_str());
            match backend.notify(title, body, urgency) {
                Ok(()) => ToolCallResult::success(
                    json!({
                        "ok": true,
                        "sent": true,
                        "title": title,
                        "summary": format!("Sent desktop notification '{title}'.")
                    })
                    .to_string(),
                ),
                Err(e) => ToolCallResult::error(format!("notify failed: {e}")),
            }
        }

        "system_info" => match backend.system_info() {
            Ok(info) => ToolCallResult::success(
                serde_json::to_string_pretty(&info).unwrap_or_else(|_| "{}".into()),
            ),
            Err(e) => ToolCallResult::error(format!("system_info failed: {e}")),
        },

        "list_processes" => {
            let name_filter = args
                .get("name_contains")
                .and_then(|v| v.as_str())
                .map(|s| s.to_lowercase());
            let only_fam = args
                .get("started_by_fam")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(50)
                .min(200) as usize;
            let fam_pids = safety.started_pids_snapshot();
            match backend.list_processes() {
                Ok(procs) => {
                    let filtered: Vec<Value> = procs
                        .into_iter()
                        .filter(|p| !only_fam || fam_pids.contains(&p.pid))
                        .filter(|p| match &name_filter {
                            Some(n) if !n.is_empty() => {
                                p.name.to_lowercase().contains(n)
                                    || p.cmdline.to_lowercase().contains(n)
                            }
                            _ => true,
                        })
                        .take(limit)
                        .map(|p| {
                            let started = fam_pids.contains(&p.pid);
                            json!({
                                "pid": p.pid,
                                "ppid": p.ppid,
                                "name": p.name,
                                "cmdline": p.cmdline,
                                "started_by_fam": started
                            })
                        })
                        .collect();
                    ToolCallResult::success(
                        json!({
                            "ok": true,
                            "count": filtered.len(),
                            "processes": filtered,
                            "summary": format!("Listed {} processes.", filtered.len())
                        })
                        .to_string(),
                    )
                }
                Err(e) => ToolCallResult::error(format!("list_processes failed: {e}")),
            }
        }

        "kill_process" => {
            let pid = match args
                .get("pid")
                .and_then(|v| v.as_u64())
                .and_then(|p| u32::try_from(p).ok())
            {
                Some(p) => p,
                None => return ToolCallResult::error("kill_process requires valid integer 'pid'"),
            };
            let force = args
                .get("signal")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("KILL"));
            match backend.kill_process(pid as Pid, force) {
                Ok(()) => ToolCallResult::success(
                    json!({
                        "ok": true,
                        "pid": pid,
                        "signal": if force { "KILL" } else { "TERM" },
                        "summary": format!("Sent {} to PID {pid}.", if force { "SIGKILL" } else { "SIGTERM" })
                    })
                    .to_string(),
                ),
                Err(e) => ToolCallResult::error(format!("kill_process failed: {e}")),
            }
        }

        other => ToolCallResult::error(format!("Unknown desktop tool: '{other}'")),
    }
}
