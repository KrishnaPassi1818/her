use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{
    AppEntry, AppId, AppSource, CommandOutput, CommandSpec, Image, InputEvent, Pid,
    PlatformBackend, PlatformError, SystemInfo, Target, UiTree, Window, WindowId,
};

/// Linux platform backend (Hyprland/Wayland & X11, polkit elevation).
#[derive(Debug, Default)]
pub struct LinuxBackend;

impl LinuxBackend {
    pub fn new() -> Self {
        Self
    }

    fn app_search_dirs() -> Vec<(PathBuf, AppSource)> {
        let mut dirs = vec![
            (PathBuf::from("/usr/share/applications"), AppSource::System),
            (
                PathBuf::from("/usr/local/share/applications"),
                AppSource::System,
            ),
            (
                PathBuf::from("/var/lib/flatpak/exports/share/applications"),
                AppSource::System,
            ),
        ];

        if let Ok(home) = env::var("HOME") {
            let h = PathBuf::from(home);
            dirs.push((h.join(".local/share/applications"), AppSource::User));
            dirs.push((
                h.join(".local/share/flatpak/exports/share/applications"),
                AppSource::User,
            ));
        }

        dirs
    }

    fn parse_desktop_file(path: &Path, source: AppSource) -> Option<AppEntry> {
        let content = fs::read_to_string(path).ok()?;
        let mut in_desktop_entry = false;
        let mut name: Option<String> = None;
        let mut exec: Option<String> = None;
        let mut categories: Vec<String> = Vec::new();
        let mut no_display = false;
        let mut hidden = false;

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                in_desktop_entry = line == "[Desktop Entry]";
                continue;
            }
            if !in_desktop_entry {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "Name" if name.is_none() => name = Some(val.to_string()),
                    "Exec" if exec.is_none() => exec = Some(clean_exec_field(val)),
                    "Categories" => {
                        categories = val
                            .split(';')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect();
                    }
                    "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
                    "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
        }

        if no_display || hidden {
            return None;
        }

        let name = name?;
        let exec = exec?;
        if exec.is_empty() {
            return None;
        }

        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&name)
            .to_string();

        Some(AppEntry {
            id: AppId(id),
            name,
            exec,
            categories,
            source,
        })
    }
}

fn clean_exec_field(raw: &str) -> String {
    raw.split_whitespace()
        .filter(|tok| !matches!(*tok, "%u" | "%U" | "%f" | "%F" | "%i" | "%c" | "%k"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn split_exec_argv(exec: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes: Option<char> = None;

    for ch in exec.chars() {
        match (in_quotes, ch) {
            (Some(q), c) if c == q => in_quotes = None,
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => in_quotes = Some(ch),
            (None, c) if c.is_whitespace() => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            (None, c) => current.push(c),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

impl PlatformBackend for LinuxBackend {
    fn list_apps(&self) -> Result<Vec<AppEntry>, PlatformError> {
        let mut by_id: HashMap<String, AppEntry> = HashMap::new();

        for (dir, source) in Self::app_search_dirs() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) == Some("desktop") {
                    if let Some(app) = Self::parse_desktop_file(&path, source) {
                        by_id.insert(app.id.0.clone(), app);
                    }
                }
            }
        }

        let mut apps: Vec<AppEntry> = by_id.into_values().collect();
        apps.sort_by_key(|a| a.name.to_lowercase());
        Ok(apps)
    }

    fn launch(&self, app: &AppId, args: &[String]) -> Result<Pid, PlatformError> {
        let apps = self.list_apps()?;
        let found = apps
            .iter()
            .find(|a| a.id.0.eq_ignore_ascii_case(&app.0) || a.name.eq_ignore_ascii_case(&app.0))
            .ok_or_else(|| PlatformError::NotFound(format!("application '{}'", app.0)))?;

        let argv = split_exec_argv(&found.exec);
        let (program, base_args) = argv
            .split_first()
            .ok_or_else(|| PlatformError::Backend(format!("empty Exec for '{}'", app.0)))?;

        let mut cmd = Command::new(program);
        cmd.args(base_args)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = cmd
            .spawn()
            .map_err(|e| PlatformError::Backend(format!("failed to launch '{program}': {e}")))?;

        Ok(child.id())
    }

    fn open_url(&self, url: &str, browser: Option<&str>) -> Result<Pid, PlatformError> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(PlatformError::InvalidCommandSpec(
                "only http:// and https:// URLs are permitted".to_string(),
            ));
        }

        let program = browser.unwrap_or("xdg-open");
        let child = Command::new(program)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                PlatformError::Backend(format!("failed to open URL with '{program}': {e}"))
            })?;

        Ok(child.id())
    }

    fn list_windows(&self) -> Result<Vec<Window>, PlatformError> {
        if let Ok(output) = Command::new("hyprctl").args(["clients", "-j"]).output() {
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                if let Ok(clients) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
                    let windows = clients
                        .into_iter()
                        .map(|c| {
                            let at = c.get("at").and_then(|v| v.as_array());
                            let size = c.get("size").and_then(|v| v.as_array());
                            let x = at
                                .and_then(|a| a.first())
                                .and_then(|v| v.as_i64())
                                .unwrap_or(0) as i32;
                            let y = at
                                .and_then(|a| a.get(1))
                                .and_then(|v| v.as_i64())
                                .unwrap_or(0) as i32;
                            let width = size
                                .and_then(|s| s.first())
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0) as u32;
                            let height = size
                                .and_then(|s| s.get(1))
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0) as u32;
                            let workspace = c
                                .get("workspace")
                                .and_then(|w| w.get("name"))
                                .and_then(|n| n.as_str())
                                .unwrap_or("unknown")
                                .to_string();

                            Window {
                                id: WindowId(
                                    c.get("address")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                ),
                                title: c
                                    .get("title")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                class: c
                                    .get("class")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                workspace,
                                x,
                                y,
                                width,
                                height,
                                focused: c
                                    .get("focusHistoryID")
                                    .and_then(|v| v.as_i64())
                                    .map(|id| id == 0)
                                    .unwrap_or(false),
                            }
                        })
                        .collect();
                    return Ok(windows);
                }
            }
        }

        if let Ok(output) = Command::new("wmctrl").args(["-lG"]).output() {
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                let windows = raw
                    .lines()
                    .filter_map(|line| {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() < 8 {
                            return None;
                        }
                        Some(Window {
                            id: WindowId(parts[0].to_string()),
                            workspace: parts[1].to_string(),
                            x: parts[2].parse().unwrap_or(0),
                            y: parts[3].parse().unwrap_or(0),
                            width: parts[4].parse().unwrap_or(0),
                            height: parts[5].parse().unwrap_or(0),
                            class: parts[6].to_string(),
                            title: parts[7..].join(" "),
                            focused: false,
                        })
                    })
                    .collect();
                return Ok(windows);
            }
        }

        Err(PlatformError::Backend(
            "unable to list windows (neither hyprctl nor wmctrl succeeded)".to_string(),
        ))
    }

    fn focus(&self, win: &WindowId) -> Result<(), PlatformError> {
        let arg = format!("address:{}", win.0);
        let status = Command::new("hyprctl")
            .args(["dispatch", "focuswindow", &arg])
            .status()
            .map_err(|e| PlatformError::Backend(format!("hyprctl focus failed: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::NotFound(win.0.clone()))
        }
    }

    fn close(&self, win: &WindowId, _force: bool) -> Result<(), PlatformError> {
        let arg = format!("address:{}", win.0);
        let status = Command::new("hyprctl")
            .args(["dispatch", "closewindow", &arg])
            .status()
            .map_err(|e| PlatformError::Backend(format!("hyprctl close failed: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::NotFound(win.0.clone()))
        }
    }

    fn system_info(&self) -> Result<SystemInfo, PlatformError> {
        let hostname = fs::read_to_string("/etc/hostname")
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let kernel = Command::new("uname")
            .arg("-r")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let cpu_model = cpuinfo
            .lines()
            .find(|l| l.starts_with("model name"))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_else(|| "unknown".to_string());
        let cpu_cores = cpuinfo
            .lines()
            .filter(|l| l.starts_with("processor"))
            .count()
            .max(1);

        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let mut mem_total_kb = 0u64;
        let mut mem_avail_kb = 0u64;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                mem_total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                mem_avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            }
        }

        let disk_summary = Command::new("df")
            .args(["-h", "/"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .nth(1)
                    .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            })
            .unwrap_or_else(|| "unknown".to_string());

        Ok(SystemInfo {
            os: env::consts::OS.to_string(),
            arch: env::consts::ARCH.to_string(),
            hostname,
            kernel,
            cpu_model,
            cpu_cores,
            mem_total_mb: mem_total_kb / 1024,
            mem_available_mb: mem_avail_kb / 1024,
            disk_summary,
        })
    }

    fn screenshot(&self, _target: &Target) -> Result<Image, PlatformError> {
        Err(PlatformError::Unsupported(
            "linux::screenshot implemented in Phase 6",
        ))
    }

    fn input(&self, _ev: &InputEvent) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "linux::input implemented in Phase 6",
        ))
    }

    fn ui_tree(&self, _win: &WindowId) -> Result<UiTree, PlatformError> {
        Err(PlatformError::Unsupported(
            "linux::ui_tree implemented in Phase 6",
        ))
    }

    fn elevate(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        spec.validate()?;
        Err(PlatformError::Unsupported(
            "linux::elevate implemented in Phase 5",
        ))
    }
}
