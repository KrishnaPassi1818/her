use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::{Image, InputEvent, PlatformError, Target, Window, WindowId};

use super::hyprland::parse_png_dimensions;

pub fn parse_wmctrl_windows(raw: &str) -> Vec<Window> {
    raw.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            // wmctrl -lGpx: <win_id> <desktop> <pid> <x> <y> <w> <h> <wm_class> <host> <title...>
            if parts.len() >= 10 {
                let pid = parts[2].parse::<u32>().ok();
                return Some(Window {
                    id: WindowId(parts[0].to_string()),
                    workspace: parts[1].to_string(),
                    pid,
                    x: parts[3].parse().unwrap_or(0),
                    y: parts[4].parse().unwrap_or(0),
                    width: parts[5].parse().unwrap_or(0),
                    height: parts[6].parse().unwrap_or(0),
                    class: parts[7].to_string(),
                    title: parts[9..].join(" "),
                    focused: false,
                });
            }
            if parts.len() >= 8 {
                return Some(Window {
                    id: WindowId(parts[0].to_string()),
                    workspace: parts[1].to_string(),
                    x: parts[2].parse().unwrap_or(0),
                    y: parts[3].parse().unwrap_or(0),
                    width: parts[4].parse().unwrap_or(0),
                    height: parts[5].parse().unwrap_or(0),
                    class: parts[6].to_string(),
                    title: parts[7..].join(" "),
                    focused: false,
                    pid: None,
                });
            }
            None
        })
        .collect()
}

pub fn list_windows() -> Result<Vec<Window>, PlatformError> {
    if let Ok(output) = Command::new("wmctrl").args(["-lGpx"]).output() {
        if output.status.success() {
            let mut wins = parse_wmctrl_windows(&String::from_utf8_lossy(&output.stdout));
            if let Ok(active) = Command::new("xdotool").args(["getactivewindow"]).output() {
                if active.status.success() {
                    if let Ok(dec_id) = String::from_utf8_lossy(&active.stdout)
                        .trim()
                        .parse::<u64>()
                    {
                        let hex = format!("0x{:08x}", dec_id);
                        for w in &mut wins {
                            if w.id.0.eq_ignore_ascii_case(&hex) {
                                w.focused = true;
                            }
                        }
                    }
                }
            }
            return Ok(wins);
        }
    }

    if let Ok(output) = Command::new("xdotool")
        .args(["search", "--onlyvisible", "--name", ".*"])
        .output()
    {
        if output.status.success() {
            let mut wins = Vec::new();
            for id_line in String::from_utf8_lossy(&output.stdout).lines() {
                let wid = id_line.trim();
                if wid.is_empty() {
                    continue;
                }
                let title = Command::new("xdotool")
                    .args(["getwindowname", wid])
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_default();
                let pid = Command::new("xdotool")
                    .args(["getwindowpid", wid])
                    .output()
                    .ok()
                    .and_then(|o| {
                        String::from_utf8_lossy(&o.stdout)
                            .trim()
                            .parse::<u32>()
                            .ok()
                    });
                wins.push(Window {
                    id: WindowId(wid.to_string()),
                    title,
                    class: "x11".to_string(),
                    workspace: "0".to_string(),
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                    focused: false,
                    pid,
                });
            }
            return Ok(wins);
        }
    }

    Err(PlatformError::Backend(
        "unable to list X11 windows (neither wmctrl nor xdotool succeeded)".to_string(),
    ))
}

pub fn focus_window(win: &WindowId) -> Result<(), PlatformError> {
    if let Ok(st) = Command::new("xdotool")
        .args(["windowactivate", "--sync", &win.0])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if st.success() {
            return Ok(());
        }
    }
    let st = Command::new("wmctrl")
        .args(["-i", "-a", &win.0])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| PlatformError::Backend(format!("x11 focus failed: {e}")))?;
    if st.success() {
        Ok(())
    } else {
        Err(PlatformError::NotFound(win.0.clone()))
    }
}

pub fn close_window(win: &WindowId, force: bool) -> Result<(), PlatformError> {
    let sub = if force { "windowkill" } else { "windowclose" };
    if let Ok(st) = Command::new("xdotool")
        .args([sub, &win.0])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if st.success() {
            return Ok(());
        }
    }
    let st = Command::new("wmctrl")
        .args(["-i", "-c", &win.0])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| PlatformError::Backend(format!("x11 close failed: {e}")))?;
    if st.success() {
        Ok(())
    } else {
        Err(PlatformError::NotFound(win.0.clone()))
    }
}

pub fn screenshot(target: &Target) -> Result<Image, PlatformError> {
    let now_nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path: PathBuf =
        std::env::temp_dir().join(format!("aanya-x11-{}-{now_nanos}.png", std::process::id()));
    let wid_arg = match target {
        Target::Window(id) => id.0.as_str(),
        _ => "root",
    };
    let ok = Command::new("import")
        .args(["-window", wid_arg])
        .arg(&tmp_path)
        .status()
        .is_ok_and(|s| s.success())
        || Command::new("scrot")
            .arg(&tmp_path)
            .status()
            .is_ok_and(|s| s.success());
    if !ok {
        let _ = fs::remove_file(&tmp_path);
        return Err(PlatformError::Unsupported(
            "X11 screenshot requires imagemagick (`import`) or `scrot`",
        ));
    }
    let data = fs::read(&tmp_path)
        .map_err(|e| PlatformError::Backend(format!("failed reading screenshot: {e}")))?;
    let _ = fs::remove_file(&tmp_path);
    let (width, height) = parse_png_dimensions(&data);
    Ok(Image {
        width,
        height,
        mime_type: "image/png".to_string(),
        data,
    })
}

pub fn input(ev: &InputEvent) -> Result<(), PlatformError> {
    match ev {
        InputEvent::TypeText { text } => {
            let out = Command::new("xdotool")
                .args(["type", "--clearmodifiers", "--delay", "5", "--", text])
                .output()
                .map_err(|e| PlatformError::Backend(format!("xdotool type failed: {e}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(PlatformError::Backend(
                    String::from_utf8_lossy(&out.stderr).to_string(),
                ))
            }
        }
        InputEvent::KeyPress { key } => {
            let chord = key.replace("enter", "Return").replace("Enter", "Return");
            let out = Command::new("xdotool")
                .args(["key", "--clearmodifiers", &chord])
                .output()
                .map_err(|e| PlatformError::Backend(format!("xdotool key failed: {e}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(PlatformError::Backend(
                    String::from_utf8_lossy(&out.stderr).to_string(),
                ))
            }
        }
        InputEvent::Click { x, y, button } => {
            let btn = match button {
                0 | 1 => "1",
                2 => "2",
                _ => "3",
            };
            let out = Command::new("xdotool")
                .args(["mousemove", &x.to_string(), &y.to_string(), "click", btn])
                .output()
                .map_err(|e| PlatformError::Backend(format!("xdotool click failed: {e}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(PlatformError::Backend(
                    String::from_utf8_lossy(&out.stderr).to_string(),
                ))
            }
        }
        InputEvent::Scroll { delta_y, .. } => {
            let btn = if *delta_y < 0 { "4" } else { "5" };
            let out = Command::new("xdotool")
                .args(["click", btn])
                .output()
                .map_err(|e| PlatformError::Backend(format!("xdotool scroll failed: {e}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(PlatformError::Backend(
                    String::from_utf8_lossy(&out.stderr).to_string(),
                ))
            }
        }
    }
}
