use std::sync::Mutex;

use crate::{
    AppEntry, AppId, CommandOutput, CommandSpec, Image, InputEvent, Pid, PlatformBackend,
    PlatformError, ProcessInfo, SystemInfo, Target, UiNode, UiTree, Window, WindowId,
};

/// In-memory mock [`PlatformBackend`] for cross-platform unit tests.
#[derive(Debug, Default)]
pub struct MockBackend {
    pub apps: Vec<AppEntry>,
    pub windows: Mutex<Vec<Window>>,
    pub processes: Mutex<Vec<ProcessInfo>>,
    pub clipboard: Mutex<String>,
    pub notifications: Mutex<Vec<(String, String, Option<String>)>>,
    pub launched: Mutex<Vec<(AppId, Vec<String>)>>,
    pub opened_urls: Mutex<Vec<(String, Option<String>)>>,
    pub opened_paths: Mutex<Vec<(String, Option<String>)>>,
    pub inputs: Mutex<Vec<InputEvent>>,
    pub killed_pids: Mutex<Vec<(Pid, bool)>>,
}

impl MockBackend {
    pub fn with_windows(self, wins: Vec<Window>) -> Self {
        if let Ok(mut g) = self.windows.lock() {
            *g = wins;
        }
        self
    }
}

impl PlatformBackend for MockBackend {
    fn list_apps(&self) -> Result<Vec<AppEntry>, PlatformError> {
        Ok(self.apps.clone())
    }

    fn launch(&self, app: &AppId, args: &[String]) -> Result<Pid, PlatformError> {
        if !self.apps.is_empty()
            && !self
                .apps
                .iter()
                .any(|a| a.id == *app || a.name.eq_ignore_ascii_case(&app.0))
        {
            return Err(PlatformError::NotFound(app.0.clone()));
        }
        if let Ok(mut guard) = self.launched.lock() {
            guard.push((app.clone(), args.to_vec()));
        }
        Ok(4242)
    }

    fn open_url(&self, url: &str, browser: Option<&str>) -> Result<Pid, PlatformError> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(PlatformError::InvalidCommandSpec(
                "only http:// and https:// URLs are permitted".to_string(),
            ));
        }
        if let Ok(mut guard) = self.opened_urls.lock() {
            guard.push((url.to_string(), browser.map(String::from)));
        }
        Ok(4243)
    }

    fn open_path(&self, path: &str, with_app: Option<&str>) -> Result<Pid, PlatformError> {
        if let Ok(mut guard) = self.opened_paths.lock() {
            guard.push((path.to_string(), with_app.map(String::from)));
        }
        Ok(4244)
    }

    fn list_windows(&self) -> Result<Vec<Window>, PlatformError> {
        Ok(self.windows.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn focus(&self, win: &WindowId) -> Result<(), PlatformError> {
        let Ok(mut guard) = self.windows.lock() else {
            return Err(PlatformError::Backend("windows lock poisoned".to_string()));
        };
        if !guard.iter().any(|w| &w.id == win) {
            return Err(PlatformError::NotFound(win.0.clone()));
        }
        for w in guard.iter_mut() {
            w.focused = &w.id == win;
        }
        Ok(())
    }

    fn close(&self, win: &WindowId, _force: bool) -> Result<(), PlatformError> {
        let Ok(mut guard) = self.windows.lock() else {
            return Err(PlatformError::Backend("windows lock poisoned".to_string()));
        };
        let before = guard.len();
        guard.retain(|w| &w.id != win);
        if guard.len() < before {
            Ok(())
        } else {
            Err(PlatformError::NotFound(win.0.clone()))
        }
    }

    fn system_info(&self) -> Result<SystemInfo, PlatformError> {
        Ok(SystemInfo {
            os: "mock".to_string(),
            arch: "x86_64".to_string(),
            hostname: "mock-host".to_string(),
            kernel: "6.0.0-mock".to_string(),
            cpu_model: "Mock CPU".to_string(),
            cpu_cores: 8,
            mem_total_mb: 16384,
            mem_available_mb: 8192,
            disk_summary: "/dev/mock 100G 40G 60G 40% /".to_string(),
            session_type: "wayland".to_string(),
            compositor: "mock-hyprland".to_string(),
            battery: Some("100%".to_string()),
        })
    }

    fn screenshot(&self, _target: &Target) -> Result<Image, PlatformError> {
        // Minimal valid 1x1 PNG bytes for deterministic tests
        Ok(Image {
            width: 1,
            height: 1,
            mime_type: "image/png".to_string(),
            data: vec![
                0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
                b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
                0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE,
                0x42, 0x60, 0x82,
            ],
        })
    }

    fn input(&self, ev: &InputEvent) -> Result<(), PlatformError> {
        if let Ok(mut guard) = self.inputs.lock() {
            guard.push(ev.clone());
        }
        Ok(())
    }

    fn ui_tree(&self, win: &WindowId) -> Result<UiTree, PlatformError> {
        Ok(UiTree {
            window_id: win.clone(),
            root: UiNode {
                ref_id: "e1".to_string(),
                role: "window".to_string(),
                name: "MockWindow".to_string(),
                value: None,
                children: vec![],
            },
        })
    }

    fn elevate(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        spec.validate()?;
        Ok(CommandOutput {
            exit_code: 0,
            stdout: "ok".to_string(),
            stderr: String::new(),
        })
    }

    fn clipboard_read(&self) -> Result<String, PlatformError> {
        Ok(self.clipboard.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn clipboard_write(&self, text: &str) -> Result<(), PlatformError> {
        if let Ok(mut g) = self.clipboard.lock() {
            *g = text.to_string();
        }
        Ok(())
    }

    fn notify(&self, title: &str, body: &str, urgency: Option<&str>) -> Result<(), PlatformError> {
        if let Ok(mut g) = self.notifications.lock() {
            g.push((
                title.to_string(),
                body.to_string(),
                urgency.map(String::from),
            ));
        }
        Ok(())
    }

    fn list_processes(&self) -> Result<Vec<ProcessInfo>, PlatformError> {
        Ok(self.processes.lock().map(|g| g.clone()).unwrap_or_default())
    }

    fn kill_process(&self, pid: Pid, force: bool) -> Result<(), PlatformError> {
        if pid <= 1 || pid == std::process::id() {
            return Err(PlatformError::PermissionDenied(format!(
                "refusing to kill protected PID {pid}"
            )));
        }
        if let Ok(mut g) = self.killed_pids.lock() {
            g.push((pid, force));
        }
        Ok(())
    }
}
