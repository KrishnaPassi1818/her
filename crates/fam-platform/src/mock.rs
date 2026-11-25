use std::sync::Mutex;

use crate::{
    AppEntry, AppId, CommandOutput, CommandSpec, Image, InputEvent, Pid, PlatformBackend,
    PlatformError, SystemInfo, Target, UiNode, UiTree, Window, WindowId,
};

/// In-memory mock [`PlatformBackend`] for cross-platform unit tests.
#[derive(Debug, Default)]
pub struct MockBackend {
    pub apps: Vec<AppEntry>,
    pub windows: Vec<Window>,
    pub launched: Mutex<Vec<(AppId, Vec<String>)>>,
    pub opened_urls: Mutex<Vec<(String, Option<String>)>>,
    pub inputs: Mutex<Vec<InputEvent>>,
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

    fn list_windows(&self) -> Result<Vec<Window>, PlatformError> {
        Ok(self.windows.clone())
    }

    fn focus(&self, win: &WindowId) -> Result<(), PlatformError> {
        if self.windows.iter().any(|w| &w.id == win) {
            Ok(())
        } else {
            Err(PlatformError::NotFound(win.0.clone()))
        }
    }

    fn close(&self, win: &WindowId, _force: bool) -> Result<(), PlatformError> {
        if self.windows.iter().any(|w| &w.id == win) {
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
        })
    }

    fn screenshot(&self, _target: &Target) -> Result<Image, PlatformError> {
        Ok(Image {
            width: 1,
            height: 1,
            mime_type: "image/png".to_string(),
            data: vec![],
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
}
