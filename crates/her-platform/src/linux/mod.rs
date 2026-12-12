pub mod desktop_entries;
pub mod hyprland;
pub mod x11;

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::{
    AppEntry, AppId, CommandOutput, CommandSpec, Image, InputEvent, Pid, PlatformBackend,
    PlatformError, ProcessInfo, SystemInfo, Target, UiTree, Window, WindowId,
};

/// Linux platform backend (Hyprland/Wayland primary, X11 fallback, polkit elevation).
#[derive(Debug, Default)]
pub struct LinuxBackend;

impl LinuxBackend {
    pub fn new() -> Self {
        Self
    }

    pub fn is_hyprland() -> bool {
        env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
            || env::var("XDG_CURRENT_DESKTOP")
                .map(|v| v.to_ascii_lowercase().contains("hyprland"))
                .unwrap_or(false)
    }

    pub fn is_wayland() -> bool {
        env::var_os("WAYLAND_DISPLAY").is_some()
            || env::var("XDG_SESSION_TYPE")
                .map(|v| v.eq_ignore_ascii_case("wayland"))
                .unwrap_or(false)
    }

    pub fn is_x11() -> bool {
        env::var_os("DISPLAY").is_some() && !Self::is_hyprland()
    }
}

fn find_available_terminal() -> Option<&'static str> {
    ["foot", "alacritty", "kitty", "xterm", "wezterm"]
        .into_iter()
        .find(|term| {
            Command::new("which")
                .arg(term)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
}

pub fn redact_cmdline(raw: &str) -> String {
    raw.split_whitespace()
        .map(|tok| {
            let lower = tok.to_ascii_lowercase();
            if lower.contains("token=")
                || lower.contains("key=")
                || lower.contains("secret=")
                || lower.contains("password=")
                || tok.starts_with("AIza")
                || tok.starts_with("sk-")
                || tok.starts_with("ghp_")
            {
                if let Some((k, _)) = tok.split_once('=') {
                    format!("{k}=[REDACTED]")
                } else {
                    "[REDACTED]".to_string()
                }
            } else {
                tok.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn read_proc_ppid(pid: Pid) -> Option<Pid> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rparen = stat.rfind(')')?;
    let after = stat.get(rparen + 2..)?;
    let mut parts = after.split_whitespace();
    let _state = parts.next()?;
    parts.next()?.parse::<Pid>().ok()
}

fn ancestor_pids(mut pid: Pid) -> HashSet<Pid> {
    let mut set = HashSet::new();
    for _ in 0..64 {
        if !set.insert(pid) || pid <= 1 {
            break;
        }
        match read_proc_ppid(pid) {
            Some(ppid) if ppid > 0 && ppid != pid => pid = ppid,
            _ => break,
        }
    }
    set
}

impl PlatformBackend for LinuxBackend {
    fn list_apps(&self) -> Result<Vec<AppEntry>, PlatformError> {
        let dirs = desktop_entries::app_search_dirs();
        Ok(desktop_entries::discover_apps_in_dirs(&dirs))
    }

    fn launch(&self, app: &AppId, args: &[String]) -> Result<Pid, PlatformError> {
        let apps = self.list_apps()?;
        let found = apps
            .iter()
            .find(|a| a.id.0.eq_ignore_ascii_case(&app.0) || a.name.eq_ignore_ascii_case(&app.0))
            .ok_or_else(|| PlatformError::NotFound(format!("application '{}'", app.0)))?;

        let argv = desktop_entries::expand_exec_argv(&found.exec, &found.name, args);
        let (program, base_args) = argv
            .split_first()
            .ok_or_else(|| PlatformError::Backend(format!("empty Exec for '{}'", app.0)))?;

        let child = if found.terminal {
            let term = find_available_terminal().ok_or_else(|| {
                PlatformError::Backend("no terminal emulator found for Terminal=true app".into())
            })?;
            let mut cmd = Command::new(term);
            cmd.arg("-e").arg(program).args(base_args);
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| PlatformError::Backend(format!("failed to launch '{term}': {e}")))?
        } else {
            let mut cmd = Command::new(program);
            cmd.args(base_args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            cmd.spawn()
                .map_err(|e| PlatformError::Backend(format!("failed to launch '{program}': {e}")))?
        };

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

    fn open_path(&self, path: &str, with_app: Option<&str>) -> Result<Pid, PlatformError> {
        if !Path::new(path).exists() {
            return Err(PlatformError::NotFound(path.to_string()));
        }
        let child = if let Some(app_name) = with_app {
            if app_name.ends_with(".desktop") {
                Command::new("gtk-launch")
                    .args([app_name, path])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            } else {
                Command::new(app_name)
                    .arg(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            }
        } else {
            Command::new("xdg-open")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        }
        .map_err(|e| PlatformError::Backend(format!("failed to open path '{path}': {e}")))?;

        Ok(child.id())
    }

    fn list_windows(&self) -> Result<Vec<Window>, PlatformError> {
        if Self::is_hyprland() {
            if let Ok(wins) = hyprland::list_windows() {
                return Ok(wins);
            }
        }
        if Self::is_x11() {
            return x11::list_windows();
        }
        hyprland::list_windows().or_else(|_| x11::list_windows())
    }

    fn focus(&self, win: &WindowId) -> Result<(), PlatformError> {
        if Self::is_hyprland() {
            return hyprland::focus_window(win);
        }
        if Self::is_x11() {
            return x11::focus_window(win);
        }
        hyprland::focus_window(win).or_else(|_| x11::focus_window(win))
    }

    fn close(&self, win: &WindowId, force: bool) -> Result<(), PlatformError> {
        if Self::is_hyprland() {
            return hyprland::close_window(win, force);
        }
        if Self::is_x11() {
            return x11::close_window(win, force);
        }
        hyprland::close_window(win, force).or_else(|_| x11::close_window(win, force))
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

        let session_type = env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| {
            if Self::is_wayland() {
                "wayland".to_string()
            } else if Self::is_x11() {
                "x11".to_string()
            } else {
                "headless".to_string()
            }
        });
        let compositor = if Self::is_hyprland() {
            "hyprland".to_string()
        } else if Self::is_x11() {
            "x11".to_string()
        } else {
            env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".to_string())
        };
        let battery = fs::read_to_string("/sys/class/power_supply/BAT0/capacity")
            .or_else(|_| fs::read_to_string("/sys/class/power_supply/BAT1/capacity"))
            .ok()
            .map(|s| format!("{}%", s.trim()));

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
            session_type,
            compositor,
            battery,
        })
    }

    fn screenshot(&self, target: &Target) -> Result<Image, PlatformError> {
        if Self::is_wayland() || Self::is_hyprland() {
            let wins = if matches!(target, Target::Window(_)) {
                self.list_windows().unwrap_or_default()
            } else {
                Vec::new()
            };
            return hyprland::screenshot(target, &wins);
        }
        if Self::is_x11() {
            return x11::screenshot(target);
        }
        Err(PlatformError::Unsupported(
            "no active Wayland or X11 display for screenshot",
        ))
    }

    fn input(&self, ev: &InputEvent) -> Result<(), PlatformError> {
        if Self::is_wayland() || Self::is_hyprland() {
            return hyprland::input(ev);
        }
        if Self::is_x11() {
            return x11::input(ev);
        }
        Err(PlatformError::Unsupported(
            "no active Wayland or X11 display for synthetic input",
        ))
    }

    fn ui_tree(&self, _win: &WindowId) -> Result<UiTree, PlatformError> {
        Err(PlatformError::Unsupported(
            "linux::ui_tree is not implemented on Wayland",
        ))
    }

    fn elevate(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        spec.validate()?;
        let output = Command::new("pkexec")
            .arg(&spec.program)
            .args(&spec.argv)
            .output()
            .map_err(|e| PlatformError::Backend(format!("pkexec failed: {e}")))?;

        Ok(CommandOutput {
            exit_code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        })
    }

    fn clipboard_read(&self) -> Result<String, PlatformError> {
        let out = if Self::is_wayland() {
            Command::new("wl-paste").arg("--no-newline").output()
        } else {
            Command::new("xclip")
                .args(["-o", "-selection", "clipboard"])
                .output()
        }
        .map_err(|e| PlatformError::Backend(format!("clipboard read failed: {e}")))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).to_string())
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            if err.contains("Nothing is copied") {
                Ok(String::new())
            } else {
                Err(PlatformError::Backend(err.to_string()))
            }
        }
    }

    fn clipboard_write(&self, text: &str) -> Result<(), PlatformError> {
        let mut child = if Self::is_wayland() {
            Command::new("wl-copy").stdin(Stdio::piped()).spawn()
        } else {
            Command::new("xclip")
                .args(["-i", "-selection", "clipboard"])
                .stdin(Stdio::piped())
                .spawn()
        }
        .map_err(|e| PlatformError::Backend(format!("clipboard write failed: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes()).map_err(|e| {
                PlatformError::Backend(format!("clipboard stdin write failed: {e}"))
            })?;
        }
        let status = child
            .wait()
            .map_err(|e| PlatformError::Backend(format!("clipboard wait failed: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::Backend(format!(
                "clipboard helper exited with {status}"
            )))
        }
    }

    fn notify(&self, title: &str, body: &str, urgency: Option<&str>) -> Result<(), PlatformError> {
        let mut cmd = Command::new("notify-send");
        if let Some(u) = urgency {
            let valid = match u.to_ascii_lowercase().as_str() {
                "low" => "low",
                "critical" => "critical",
                _ => "normal",
            };
            cmd.args(["--urgency", valid]);
        }
        cmd.args(["--", title, body]);
        let out = cmd
            .output()
            .map_err(|e| PlatformError::Backend(format!("notify-send failed: {e}")))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(PlatformError::Backend(
                String::from_utf8_lossy(&out.stderr).to_string(),
            ))
        }
    }

    fn list_processes(&self) -> Result<Vec<ProcessInfo>, PlatformError> {
        let mut procs = Vec::new();
        let Ok(entries) = fs::read_dir("/proc") else {
            return Err(PlatformError::Backend("failed to read /proc".to_string()));
        };
        for entry in entries.flatten() {
            let name_os = entry.file_name();
            let Some(pid_str) = name_os.to_str() else {
                continue;
            };
            let Ok(pid) = pid_str.parse::<Pid>() else {
                continue;
            };
            let pdir = entry.path();
            let comm = fs::read_to_string(pdir.join("comm"))
                .unwrap_or_default()
                .trim()
                .to_string();
            if comm.is_empty() {
                continue;
            }
            let ppid = read_proc_ppid(pid).unwrap_or(0);
            let cmdline_bytes = fs::read(pdir.join("cmdline")).unwrap_or_default();
            let raw_cmd = cmdline_bytes
                .split(|&b| b == 0)
                .filter(|s| !s.is_empty())
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .collect::<Vec<_>>()
                .join(" ");
            procs.push(ProcessInfo {
                pid,
                ppid,
                name: comm,
                cmdline: redact_cmdline(&raw_cmd),
            });
        }
        procs.sort_by_key(|p| p.pid);
        Ok(procs)
    }

    fn kill_process(&self, pid: Pid, force: bool) -> Result<(), PlatformError> {
        let self_pid = std::process::id();
        let ancestors = ancestor_pids(self_pid);
        if pid <= 1 || pid == self_pid || ancestors.contains(&pid) {
            return Err(PlatformError::PermissionDenied(format!(
                "refusing to kill protected PID {pid} (PID 1, self, or ancestor)"
            )));
        }
        let comm = fs::read_to_string(format!("/proc/{pid}/comm"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let cmdline = fs::read(format!("/proc/{pid}/cmdline"))
            .map(|b| String::from_utf8_lossy(&b).to_ascii_lowercase())
            .unwrap_or_default();
        if (comm == "her" || comm == "aanya" || comm == "fam")
            || comm == "anarc-ctl"
            || cmdline.contains("anarc-ctl")
        {
            return Err(PlatformError::PermissionDenied(format!(
                "refusing to kill protected her/ANARC process PID {pid} ({comm})"
            )));
        }

        let sig = if force { "-KILL" } else { "-TERM" };
        let status = Command::new("kill")
            .args([sig, &pid.to_string()])
            .status()
            .map_err(|e| PlatformError::Backend(format!("kill failed: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::NotFound(format!("PID {pid}")))
        }
    }
}
