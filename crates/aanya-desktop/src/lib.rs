//! Desktop automation tools (`aanya-desktop-core`) with G4 focus guard (`R-P5-04`) and full
//! `aanya-desktop` tool parity (`AX-2`).

use aanya_desktop::default_apps_toml_path;
use aanya_desktop::tools::{all_tool_definitions, dispatch_tool_call_with_state};
use aanya_platform::PlatformBackend;
use aanya_platform::safety::DesktopSafetyState;
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use aanya_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use std::path::PathBuf;
use std::sync::Arc;

/// G4 focus guard: blocks synthetic input when a sensitive window has focus.
pub fn is_guarded_focus_window(window_title: &str) -> bool {
    let low = window_title.to_lowercase();
    [
        "alacritty",
        "kitty",
        "ghostty",
        "foot",
        "wezterm",
        "gnome-terminal",
        "sudo",
        "polkit",
        "pinentry",
        "1password",
        "bitwarden",
        "keepass",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

fn tier_and_short_desc(tool_name: &str) -> (Tier, &'static str) {
    match tool_name {
        "apps_list" => (Tier::ReadOnly, "List installed desktop apps"),
        "apps_search" => (Tier::ReadOnly, "Find installed app by name"),
        "app_open" => (Tier::PromptWrite, "Open or launch an installed app"),
        "open_path" => (Tier::PromptWrite, "Open a file or folder path"),
        "open_url" => (Tier::PromptWrite, "Open URL in default browser"),
        "windows_list" => (Tier::ReadOnly, "List open desktop windows"),
        "focus_window" => (Tier::WorkspaceWrite, "Focus a desktop window"),
        "close_window" => (Tier::PromptWrite, "Close an open desktop window"),
        "wait_for" => (Tier::ReadOnly, "Wait for window, process, or file"),
        "type_text" => (Tier::ShellControl, "Type text into a target window"),
        "press_keys" => (Tier::ShellControl, "Send key chord to a window"),
        "mouse_click" => (Tier::ShellControl, "Click coordinates in a window"),
        "screenshot" => (Tier::WorkspaceWrite, "Capture PNG screenshot to workspace"),
        "clipboard_read" => (Tier::ReadOnly, "Read text from system clipboard"),
        "clipboard_write" => (Tier::WorkspaceWrite, "Copy text to system clipboard"),
        "notify" => (Tier::ReadOnly, "Send a desktop notification"),
        "system_info" => (Tier::ReadOnly, "Read host OS and session info"),
        "list_processes" => (Tier::ReadOnly, "List running host processes"),
        "kill_process" => (Tier::ShellControl, "Terminate a process by PID"),
        _ => (Tier::ShellControl, "Desktop system action"),
    }
}

fn concise_description(tool_name: &str, fallback: &str) -> String {
    match tool_name {
        "app_open" => {
            "Open or launch an installed desktop application by id or name using argv only."
                .to_owned()
        }
        "clipboard_write" => "Copy or write text to the system clipboard.".to_owned(),
        "type_text" => "Type text into a targeted or focused desktop window (4 KB cap).".to_owned(),
        "close_window" => "Close an open desktop window by window id.".to_owned(),
        _ => fallback.to_owned(),
    }
}

pub struct DesktopBridgeTool {
    remote_name: String,
    backend: Arc<dyn PlatformBackend>,
    apps_toml_path: PathBuf,
    safety: Arc<DesktopSafetyState>,
    spec: ToolSpec,
}

impl Tool for DesktopBridgeTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let res = dispatch_tool_call_with_state(
                &*self.backend,
                &self.apps_toml_path,
                &self.safety,
                &self.remote_name,
                input,
            );
            let text = res
                .content
                .into_iter()
                .map(|c| c.text)
                .collect::<Vec<_>>()
                .join("\n");
            Ok(ToolOutput {
                content: text,
                is_error: res.is_error.unwrap_or(false),
                ..Default::default()
            })
        })
    }
}

/// Registers all 19 desktop/system tools in `registry` with shared safety state.
pub fn register_all_desktop_tools(
    registry: &mut ToolRegistry,
    backend: &Arc<dyn PlatformBackend>,
    apps_toml_path: Option<PathBuf>,
    denylist_apps: Vec<String>,
    denylist_window_classes: Vec<String>,
) {
    let path = apps_toml_path.unwrap_or_else(default_apps_toml_path);
    let safety = Arc::new(DesktopSafetyState::new());
    safety.set_denylists(denylist_apps, denylist_window_classes);

    for def in all_tool_definitions() {
        let (tier, short_desc) = tier_and_short_desc(&def.name);
        let annotations = def
            .annotations
            .map_or_else(ToolAnnotations::default, |ann| ToolAnnotations {
                read_only_hint: ann.read_only_hint,
                destructive_hint: ann.destructive_hint,
                idempotent_hint: ann.idempotent_hint,
                open_world_hint: ann.open_world_hint,
            });
        let spec = ToolSpec {
            name: format!("desktop.{}", def.name),
            alias: format!("desktop_{}", def.name),
            description: concise_description(&def.name, &def.description),
            short_description: Some(short_desc.to_owned()),
            input_schema: def.input_schema,
            annotations,
            category: "desktop".to_owned(),
            tool_group: Some("desktop.apps".to_owned()),
            tainted_output: None,
            tier,
            timeout_ms: 15_000,
        };
        registry.register(Arc::new(DesktopBridgeTool {
            remote_name: def.name,
            backend: Arc::clone(backend),
            apps_toml_path: path.clone(),
            safety: Arc::clone(&safety),
            spec,
        }));
    }
}

pub struct WindowsListTool {
    backend: Arc<dyn PlatformBackend>,
    spec: ToolSpec,
}

impl WindowsListTool {
    pub fn new(backend: Arc<dyn PlatformBackend>) -> Self {
        Self {
            backend,
            spec: ToolSpec {
                name: "desktop.windows_list".to_owned(),
                alias: "desktop_windows_list".to_owned(),
                description: "List visible desktop windows".to_owned(),
                short_description: Some("List open desktop windows".to_owned()),
                input_schema: serde_json::json!({ "type": "object", "properties": {} }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(true),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(true),
                    open_world_hint: Some(false),
                },
                category: "desktop".to_owned(),
                tool_group: Some("desktop.apps".to_owned()),
                tainted_output: None,
                tier: Tier::ReadOnly,
                timeout_ms: 10_000,
            },
        }
    }
}

impl Tool for WindowsListTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        _input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let windows = self
                .backend
                .list_windows()
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            let content =
                serde_json::to_string(&windows).map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput {
                content,
                ..Default::default()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aanya_platform::mock::MockBackend;

    #[test]
    fn g4_focus_guard_blocks_terminals_and_polkit() {
        assert!(is_guarded_focus_window("Alacritty - bash"));
        assert!(is_guarded_focus_window(
            "polkit-gnome-authentication-agent-1"
        ));
        assert!(!is_guarded_focus_window("fx-calc"));
    }

    #[test]
    fn desktop_tool_descriptions_within_limits_and_retriever_selects_expected_tools() {
        let mut reg = ToolRegistry::new();
        let backend: Arc<dyn PlatformBackend> = Arc::new(MockBackend::default());
        register_all_desktop_tools(&mut reg, &backend, None, Vec::new(), Vec::new());

        assert_eq!(reg.specs().len(), 19);
        for spec in reg.specs() {
            assert!(
                spec.description.split_whitespace().count() <= 25,
                "description too long for {}: {}",
                spec.alias,
                spec.description
            );
            if let Some(sd) = &spec.short_description {
                assert!(
                    sd.split_whitespace().count() <= 8,
                    "short_description too long for {}: {}",
                    spec.alias,
                    sd
                );
            }
        }

        let core = ["fs_read_file", "fs_write_file"];
        let q1 = reg.retrieve("open calculator", core.as_slice(), 6);
        assert!(q1.iter().any(|s| s.alias == "desktop_app_open"));

        let q2 = reg.retrieve("close that window", core.as_slice(), 6);
        assert!(q2.iter().any(|s| s.alias == "desktop_close_window"));

        let q3 = reg.retrieve("type hello into the editor", core.as_slice(), 6);
        assert!(q3.iter().any(|s| s.alias == "desktop_type_text"));

        let q4 = reg.retrieve("copy this to clipboard", core.as_slice(), 6);
        assert!(q4.iter().any(|s| s.alias == "desktop_clipboard_write"));
    }
}
