use std::path::Path;

use fam_platform::{AppId, PlatformBackend};
use serde_json::{json, Value};

use crate::protocol::{ToolAnnotation, ToolCallResult, ToolDefinition};
use crate::registry::{sync_app_registry, AppRegistryEntry};

pub fn all_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "apps_list".into(),
            description: "Discover installed system and user applications and sync ~/.fam/apps.toml.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "enum": ["all", "system", "user"],
                        "description": "Filter by application source (default: all)"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 200,
                        "description": "Maximum number of apps to return (default: 50)"
                    }
                }
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "apps_search".into(),
            description: "Search discovered system and user applications by name, id, category, or executable.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query (e.g. 'firefox', 'vscode', 'editor')"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "Maximum matches to return (default: 15)"
                    }
                }
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "app_open".into(),
            description: "Launch an allowlisted application by registry id or name using argv array only (never shell strings).".into(),
            input_schema: json!({
                "type": "object",
                "required": ["app"],
                "properties": {
                    "app": {
                        "type": "string",
                        "description": "Application registry id or display name"
                    },
                    "args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional argv arguments passed to the application"
                    },
                    "files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional file or folder paths to open in the application"
                    }
                }
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
        ToolDefinition {
            name: "open_url".into(),
            description: "Open an http:// or https:// URL in the default or specified browser.".into(),
            input_schema: json!({
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": {
                        "type": "string",
                        "description": "URL starting with http:// or https://"
                    },
                    "browser": {
                        "type": "string",
                        "description": "Optional browser executable name"
                    }
                }
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
        ToolDefinition {
            name: "windows_list".into(),
            description: "List currently open desktop windows with title, class, workspace, geometry, and focus state.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "system_info".into(),
            description: "Read-only host system telemetry (OS, kernel, CPU, RAM, disk).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        },
    ]
}

fn score_app(entry: &AppRegistryEntry, query_lower: &str) -> i32 {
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
    match tool_name {
        "apps_list" => {
            let source_filter = args.get("source").and_then(|v| v.as_str()).unwrap_or("all");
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
                        .take(limit)
                        .collect();
                    ToolCallResult::success(
                        serde_json::to_string_pretty(&json!({
                            "total": entries.len(),
                            "returned": filtered.len(),
                            "apps_toml": apps_toml_path.display().to_string(),
                            "apps": filtered,
                        }))
                        .unwrap_or_else(|_| "{}".into()),
                    )
                }
                Err(e) => ToolCallResult::error(format!("apps_list failed: {e}")),
            }
        }

        "apps_search" => {
            let query = args
                .get("query")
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
                            let s = score_app(&e, &q_lower);
                            if s > 0 {
                                Some((s, e))
                            } else {
                                None
                            }
                        })
                        .collect();
                    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
                    let matches: Vec<AppRegistryEntry> =
                        scored.into_iter().take(limit).map(|(_, e)| e).collect();
                    ToolCallResult::success(
                        serde_json::to_string_pretty(&json!({
                            "query": query,
                            "count": matches.len(),
                            "matches": matches,
                        }))
                        .unwrap_or_else(|_| "{}".into()),
                    )
                }
                Err(e) => ToolCallResult::error(format!("apps_search failed: {e}")),
            }
        }

        "app_open" => {
            let app = args
                .get("app")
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

            if let Some(entry) = matched {
                if !entry.allowed {
                    return ToolCallResult::error(format!(
                        "PermissionDenied: application '{}' is blocked (allowed = false) in {}",
                        entry.id,
                        apps_toml_path.display()
                    ));
                }
                match backend.launch(&AppId(entry.id.clone()), &launch_args) {
                    Ok(pid) => ToolCallResult::success(
                        serde_json::to_string_pretty(&json!({
                            "launched": true,
                            "app": entry.id,
                            "name": entry.name,
                            "pid": pid,
                            "args": launch_args,
                        }))
                        .unwrap_or_else(|_| "{}".into()),
                    ),
                    Err(e) => ToolCallResult::error(format!("app_open failed: {e}")),
                }
            } else {
                ToolCallResult::error(format!(
                    "Application '{app}' not found in registry. Run apps_search first."
                ))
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
                Ok(pid) => ToolCallResult::success(
                    serde_json::to_string_pretty(&json!({
                        "opened": true,
                        "url": url,
                        "pid": pid,
                    }))
                    .unwrap_or_else(|_| "{}".into()),
                ),
                Err(e) => ToolCallResult::error(format!("open_url failed: {e}")),
            }
        }

        "windows_list" => match backend.list_windows() {
            Ok(windows) => ToolCallResult::success(
                serde_json::to_string_pretty(&json!({
                    "count": windows.len(),
                    "windows": windows,
                }))
                .unwrap_or_else(|_| "{}".into()),
            ),
            Err(e) => ToolCallResult::error(format!("windows_list failed: {e}")),
        },

        "system_info" => match backend.system_info() {
            Ok(info) => ToolCallResult::success(
                serde_json::to_string_pretty(&info).unwrap_or_else(|_| "{}".into()),
            ),
            Err(e) => ToolCallResult::error(format!("system_info failed: {e}")),
        },

        other => ToolCallResult::error(format!("Unknown desktop tool: '{other}'")),
    }
}
