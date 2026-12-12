use std::collections::HashSet;
use std::sync::Mutex;

use crate::{Pid, PlatformError, Window, WindowId};

pub const MAX_TYPE_TEXT_BYTES: usize = 4096;
pub const MAX_KEY_CHORD_KEYS: usize = 5;
pub const MAX_SCREENSHOT_PIXELS: u64 = 8_000_000;

pub const DEFAULT_DENYLIST_APPS: &[&str] = &[
    "sudo",
    "pkexec",
    "doas",
    "pacman",
    "yay",
    "paru",
    "apt",
    "apt-get",
    "dnf",
    "1password",
    "bitwarden",
    "keepassxc",
    "keepass",
];

pub const DEFAULT_DENYLIST_WINDOW_CLASSES: &[&str] = &[
    "1password",
    "bitwarden",
    "keepass",
    "keepassxc",
    "polkit",
    "pinentry",
    "hyprlock",
    "swaylock",
    "i3lock",
];

/// Shared safety state for desktop automation (tracked launched PIDs, focused target window, denylists).
#[derive(Debug, Default)]
pub struct DesktopSafetyState {
    started_pids: Mutex<HashSet<Pid>>,
    last_focused_window: Mutex<Option<WindowId>>,
    denylist_apps: Mutex<Vec<String>>,
    denylist_window_classes: Mutex<Vec<String>>,
}

impl DesktopSafetyState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_denylists(&self, apps: Vec<String>, window_classes: Vec<String>) {
        if let Ok(mut g) = self.denylist_apps.lock() {
            *g = apps;
        }
        if let Ok(mut g) = self.denylist_window_classes.lock() {
            *g = window_classes;
        }
    }

    pub fn record_started_pid(&self, pid: Pid) {
        if let Ok(mut g) = self.started_pids.lock() {
            g.insert(pid);
        }
    }

    pub fn is_started_by_fam(&self, pid: Pid) -> bool {
        self.started_pids
            .lock()
            .map(|g| g.contains(&pid))
            .unwrap_or(false)
    }

    pub fn started_pids_snapshot(&self) -> HashSet<Pid> {
        self.started_pids
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_focused_window(&self, win: WindowId) {
        if let Ok(mut g) = self.last_focused_window.lock() {
            *g = Some(win);
        }
    }

    pub fn focused_window(&self) -> Option<WindowId> {
        self.last_focused_window.lock().ok().and_then(|g| g.clone())
    }

    pub fn check_app_allowed(
        &self,
        app_id_or_exec: &str,
        args: &[String],
    ) -> Result<(), PlatformError> {
        let low = app_id_or_exec.to_ascii_lowercase();
        let base = std::path::Path::new(&low)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&low);

        // Block launching shells with `-c`
        if matches!(base, "sh" | "bash" | "zsh" | "fish" | "dash")
            && args.iter().any(|a| a == "-c" || a == "-lc")
        {
            return Err(PlatformError::PermissionDenied(format!(
                "refusing to launch shell '{base}' with -c via desktop app_open"
            )));
        }

        let extra: Vec<String> = self
            .denylist_apps
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        for blocked in DEFAULT_DENYLIST_APPS
            .iter()
            .copied()
            .chain(extra.iter().map(String::as_str))
        {
            if base == blocked || low.contains(blocked) {
                return Err(PlatformError::PermissionDenied(format!(
                    "application '{app_id_or_exec}' is blocked by desktop safety denylist ({blocked})"
                )));
            }
        }
        Ok(())
    }

    pub fn check_window_input_allowed(
        &self,
        explicit_window_id: Option<&str>,
        windows: &[Window],
    ) -> Result<WindowId, PlatformError> {
        let target_id = match explicit_window_id {
            Some(id) if !id.trim().is_empty() => WindowId(id.trim().to_string()),
            _ => self.focused_window().ok_or_else(|| {
                PlatformError::PermissionDenied(
                    "no_target_window: call focus_window or pass window_id first".to_string(),
                )
            })?,
        };

        if let Some(win) = windows.iter().find(|w| w.id == target_id) {
            let class_low = win.class.to_ascii_lowercase();
            let title_low = win.title.to_ascii_lowercase();
            let extra: Vec<String> = self
                .denylist_window_classes
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            for blocked in DEFAULT_DENYLIST_WINDOW_CLASSES
                .iter()
                .copied()
                .chain(extra.iter().map(String::as_str))
            {
                if class_low.contains(blocked) || title_low.contains(blocked) {
                    return Err(PlatformError::PermissionDenied(format!(
                        "input blocked for denylisted window '{}' (class='{}', matched '{blocked}')",
                        win.title, win.class
                    )));
                }
            }
            if title_low.contains("sudo") || title_low.contains("password") {
                return Err(PlatformError::PermissionDenied(format!(
                    "input blocked into sensitive password/sudo prompt window '{}'",
                    win.title
                )));
            }
        }

        Ok(target_id)
    }
}

pub fn validate_text_cap(text: &str) -> Result<(), PlatformError> {
    if text.len() > MAX_TYPE_TEXT_BYTES {
        return Err(PlatformError::InvalidCommandSpec(format!(
            "text length {} exceeds {MAX_TYPE_TEXT_BYTES} byte limit",
            text.len()
        )));
    }
    Ok(())
}

pub fn validate_key_chord(keys: &str) -> Result<(), PlatformError> {
    let count = keys.split('+').filter(|k| !k.trim().is_empty()).count();
    if count == 0 || count > MAX_KEY_CHORD_KEYS {
        return Err(PlatformError::InvalidCommandSpec(format!(
            "key chord '{keys}' must contain 1..={MAX_KEY_CHORD_KEYS} keys"
        )));
    }
    Ok(())
}
