//! Desktop automation tools (`fam-desktop-core`) with G4 focus guard (`R-P5-04`).

use fam_platform::PlatformBackend;
use fam_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use fam_types::{Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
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
                short_description: None,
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

    #[test]
    fn g4_focus_guard_blocks_terminals_and_polkit() {
        assert!(is_guarded_focus_window("Alacritty - bash"));
        assert!(is_guarded_focus_window(
            "polkit-gnome-authentication-agent-1"
        ));
        assert!(!is_guarded_focus_window("fx-calc"));
    }
}
