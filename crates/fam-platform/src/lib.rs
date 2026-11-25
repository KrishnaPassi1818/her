//! Cross-platform OS abstraction for `fam` desktop and admin MCP servers.
//!
//! Provides the [`PlatformBackend`] trait with OS-specific implementations
//! for Linux (`linux`) and Windows (`windows`), plus a [`MockBackend`] for
//! cross-platform unit testing.

pub mod mock;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "windows")]
pub mod windows;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Unique identifier for a discovered application.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AppId(pub String);

/// Unique identifier for a desktop window.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowId(pub String);

/// Process identifier.
pub type Pid = u32;

/// Discovered desktop application entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: AppId,
    pub name: String,
    pub exec: String,
    pub categories: Vec<String>,
    pub source: AppSource,
}

/// Origin of a discovered application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppSource {
    System,
    User,
}

/// Desktop window metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub id: WindowId,
    pub title: String,
    pub class: String,
    pub workspace: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub focused: bool,
}

/// Screenshot capture target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Screen,
    Window(WindowId),
    Region {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
}

/// Captured image payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub mime_type: String,
    pub data: Vec<u8>,
}

/// Synthetic input event (last resort).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputEvent {
    TypeText { text: String },
    KeyPress { key: String },
    Click { x: i32, y: i32, button: u8 },
    Scroll { delta_x: i32, delta_y: i32 },
}

/// Compact accessibility tree node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiNode {
    pub ref_id: String,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub children: Vec<UiNode>,
}

/// Accessibility tree for a window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTree {
    pub window_id: WindowId,
    pub root: UiNode,
}

/// Structured privileged command specification (no shell strings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: String,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub env_allow: Vec<String>,
    pub timeout_secs: u64,
    pub reason: String,
}

impl CommandSpec {
    /// Validate that the command spec does not invoke a shell or contain metacharacters.
    pub fn validate(&self) -> Result<(), PlatformError> {
        let prog = self.program.trim();
        if prog.is_empty() {
            return Err(PlatformError::InvalidCommandSpec(
                "program must not be empty".to_string(),
            ));
        }

        let forbidden_shells = [
            "sh",
            "bash",
            "zsh",
            "fish",
            "cmd",
            "cmd.exe",
            "powershell",
            "pwsh",
        ];
        let base = std::path::Path::new(prog)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(prog)
            .to_ascii_lowercase();
        if forbidden_shells.contains(&base.as_str()) {
            return Err(PlatformError::InvalidCommandSpec(format!(
                "shell interpreter '{prog}' is forbidden in CommandSpec"
            )));
        }

        let metachars = ['|', '&', ';', '>', '<', '`', '$', '\n', '\r'];
        for arg in std::iter::once(prog).chain(self.argv.iter().map(String::as_str)) {
            if arg.chars().any(|c| metachars.contains(&c)) {
                return Err(PlatformError::InvalidCommandSpec(format!(
                    "shell metacharacter detected in argument '{arg}'"
                )));
            }
        }

        Ok(())
    }
}

/// Output from a privileged command execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Read-only host system telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemInfo {
    pub os: String,
    pub arch: String,
    pub hostname: String,
    pub kernel: String,
    pub cpu_model: String,
    pub cpu_cores: usize,
    pub mem_total_mb: u64,
    pub mem_available_mb: u64,
    pub disk_summary: String,
}

/// Errors returned by [`PlatformBackend`] implementations.
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("operation not implemented on this platform: {0}")]
    Unsupported(&'static str),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("invalid command spec: {0}")]
    InvalidCommandSpec(String),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("backend error: {0}")]
    Backend(String),
}

/// Unified OS control trait implemented per platform (Linux & Windows).
pub trait PlatformBackend: Send + Sync {
    fn list_apps(&self) -> Result<Vec<AppEntry>, PlatformError>;
    fn launch(&self, app: &AppId, args: &[String]) -> Result<Pid, PlatformError>;
    fn open_url(&self, url: &str, browser: Option<&str>) -> Result<Pid, PlatformError>;
    fn list_windows(&self) -> Result<Vec<Window>, PlatformError>;
    fn focus(&self, win: &WindowId) -> Result<(), PlatformError>;
    fn close(&self, win: &WindowId, force: bool) -> Result<(), PlatformError>;
    fn system_info(&self) -> Result<SystemInfo, PlatformError>;
    fn screenshot(&self, target: &Target) -> Result<Image, PlatformError>;
    fn input(&self, ev: &InputEvent) -> Result<(), PlatformError>;
    fn ui_tree(&self, win: &WindowId) -> Result<UiTree, PlatformError>;
    fn elevate(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError>;
}

/// Construct the default [`PlatformBackend`] for the current operating system.
pub fn default_backend() -> Box<dyn PlatformBackend> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxBackend::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsBackend::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Box::new(mock::MockBackend::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_spec_rejects_empty_program() {
        let spec = CommandSpec {
            program: "   ".to_string(),
            argv: vec![],
            cwd: None,
            env_allow: vec![],
            timeout_secs: 30,
            reason: "test".to_string(),
        };
        assert!(matches!(
            spec.validate(),
            Err(PlatformError::InvalidCommandSpec(_))
        ));
    }

    #[test]
    fn command_spec_rejects_shells_and_metachars() {
        let sh_spec = CommandSpec {
            program: "/bin/sh".to_string(),
            argv: vec!["-c".to_string(), "id".to_string()],
            cwd: None,
            env_allow: vec![],
            timeout_secs: 30,
            reason: "test".to_string(),
        };
        assert!(matches!(
            sh_spec.validate(),
            Err(PlatformError::InvalidCommandSpec(_))
        ));

        let pipe_spec = CommandSpec {
            program: "pacman".to_string(),
            argv: vec!["-S".to_string(), "foo | rm -rf /".to_string()],
            cwd: None,
            env_allow: vec![],
            timeout_secs: 30,
            reason: "test".to_string(),
        };
        assert!(matches!(
            pipe_spec.validate(),
            Err(PlatformError::InvalidCommandSpec(_))
        ));
    }

    #[test]
    fn command_spec_accepts_clean_argv() {
        let spec = CommandSpec {
            program: "pacman".to_string(),
            argv: vec!["-Qi".to_string(), "neovim".to_string()],
            cwd: None,
            env_allow: vec![],
            timeout_secs: 30,
            reason: "inspect package".to_string(),
        };
        assert!(spec.validate().is_ok());
    }

    #[test]
    fn default_backend_initializes() {
        let backend = default_backend();
        let _ = backend.list_apps();
    }
}
