use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{
    AppEntry, AppId, AppSource, CommandOutput, CommandSpec, Image, InputEvent, Pid,
    PlatformBackend, PlatformError, SystemInfo, Target, UiTree, Window, WindowId,
};

/// Windows platform backend (Win32, Start Menu discovery, UIA, UAC elevation).
#[derive(Debug, Default)]
pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        Self
    }

    fn scan_start_menu(dir: &Path, source: AppSource, out: &mut Vec<AppEntry>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                Self::scan_start_menu(&path, source, out);
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase);
            if matches!(ext.as_deref(), Some("lnk") | Some("exe")) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    out.push(AppEntry {
                        id: AppId(stem.to_string()),
                        name: stem.to_string(),
                        exec: path.to_string_lossy().to_string(),
                        categories: vec![],
                        source,
                        generic_name: None,
                        keywords: vec![],
                        terminal: false,
                    });
                }
            }
        }
    }
}

impl PlatformBackend for WindowsBackend {
    fn list_apps(&self) -> Result<Vec<AppEntry>, PlatformError> {
        let mut apps = Vec::new();
        if let Ok(program_data) = env::var("ProgramData") {
            let dir = PathBuf::from(program_data).join("Microsoft\\Windows\\Start Menu\\Programs");
            Self::scan_start_menu(&dir, AppSource::System, &mut apps);
        }
        if let Ok(app_data) = env::var("APPDATA") {
            let dir = PathBuf::from(app_data).join("Microsoft\\Windows\\Start Menu\\Programs");
            Self::scan_start_menu(&dir, AppSource::User, &mut apps);
        }
        apps.sort_by_key(|a| a.name.to_lowercase());
        Ok(apps)
    }

    fn launch(&self, app: &AppId, args: &[String]) -> Result<Pid, PlatformError> {
        let apps = self.list_apps()?;
        let exec = apps
            .iter()
            .find(|a| a.id.0.eq_ignore_ascii_case(&app.0) || a.name.eq_ignore_ascii_case(&app.0))
            .map(|a| a.exec.clone())
            .unwrap_or_else(|| app.0.clone());

        let child = Command::new(&exec)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| PlatformError::Backend(format!("failed to launch '{exec}': {e}")))?;

        Ok(child.id())
    }

    fn open_url(&self, url: &str, browser: Option<&str>) -> Result<Pid, PlatformError> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(PlatformError::InvalidCommandSpec(
                "only http:// and https:// URLs are permitted".to_string(),
            ));
        }

        let child = if let Some(b) = browser {
            Command::new(b)
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        } else {
            Command::new("explorer.exe")
                .arg(url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        }
        .map_err(|e| PlatformError::Backend(format!("failed to open URL: {e}")))?;

        Ok(child.id())
    }

    fn list_windows(&self) -> Result<Vec<Window>, PlatformError> {
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Get-Process | Where-Object {$_.MainWindowTitle -ne ''} | Select-Object Id,ProcessName,MainWindowTitle | ConvertTo-Json -Compress",
            ])
            .output()
            .map_err(|e| PlatformError::Backend(format!("powershell list_windows failed: {e}")))?;

        if !output.status.success() {
            return Err(PlatformError::Backend(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        let parsed: serde_json::Value =
            serde_json::from_str(raw.trim()).unwrap_or(serde_json::json!([]));
        let items = match parsed {
            serde_json::Value::Array(arr) => arr,
            obj @ serde_json::Value::Object(_) => vec![obj],
            _ => vec![],
        };

        Ok(items
            .into_iter()
            .map(|v| Window {
                id: WindowId(
                    v.get("Id")
                        .and_then(|x| x.as_i64())
                        .unwrap_or(0)
                        .to_string(),
                ),
                title: v
                    .get("MainWindowTitle")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                class: v
                    .get("ProcessName")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                workspace: "desktop".to_string(),
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                focused: false,
                pid: None,
            })
            .collect())
    }

    fn focus(&self, _win: &WindowId) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "windows::focus implemented in Phase 6",
        ))
    }

    fn close(&self, win: &WindowId, force: bool) -> Result<(), PlatformError> {
        let mut cmd = Command::new("taskkill");
        if force {
            cmd.arg("/F");
        }
        cmd.args(["/PID", &win.0]);
        let status = cmd
            .status()
            .map_err(|e| PlatformError::Backend(format!("taskkill failed: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::NotFound(win.0.clone()))
        }
    }

    fn system_info(&self) -> Result<SystemInfo, PlatformError> {
        Ok(SystemInfo {
            os: env::consts::OS.to_string(),
            arch: env::consts::ARCH.to_string(),
            hostname: env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown".to_string()),
            kernel: "windows".to_string(),
            cpu_model: env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "unknown".to_string()),
            cpu_cores: env::var("NUMBER_OF_PROCESSORS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(1),
            mem_total_mb: 0,
            mem_available_mb: 0,
            disk_summary: "C:\\".to_string(),
            session_type: "win32".to_string(),
            compositor: "dwm".to_string(),
            battery: None,
        })
    }

    fn screenshot(&self, _target: &Target) -> Result<Image, PlatformError> {
        Err(PlatformError::Unsupported(
            "windows::screenshot implemented in Phase 6",
        ))
    }

    fn input(&self, _ev: &InputEvent) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "windows::input implemented in Phase 6",
        ))
    }

    fn ui_tree(&self, _win: &WindowId) -> Result<UiTree, PlatformError> {
        Err(PlatformError::Unsupported(
            "windows::ui_tree implemented in Phase 6",
        ))
    }

    fn elevate(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        spec.validate()?;
        Err(PlatformError::Unsupported(
            "windows::elevate implemented in Phase 5",
        ))
    }
}
