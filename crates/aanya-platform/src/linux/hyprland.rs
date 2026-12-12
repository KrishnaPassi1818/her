use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::{Image, InputEvent, PlatformError, Target, Window, WindowId};

pub fn parse_hyprctl_clients(raw: &str) -> Result<Vec<Window>, PlatformError> {
    let clients: Vec<serde_json::Value> = serde_json::from_str(raw)
        .map_err(|e| PlatformError::Backend(format!("invalid hyprctl clients JSON: {e}")))?;
    Ok(clients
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
            let pid = c
                .get("pid")
                .and_then(|v| v.as_u64())
                .and_then(|p| u32::try_from(p).ok());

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
                pid,
            }
        })
        .collect())
}

pub fn parse_hyprctl_activewindow(raw: &str) -> Result<Option<Window>, PlatformError> {
    let c: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| PlatformError::Backend(format!("invalid hyprctl activewindow JSON: {e}")))?;
    let addr = c.get("address").and_then(|v| v.as_str()).unwrap_or("");
    if addr.is_empty() {
        return Ok(None);
    }
    let list = parse_hyprctl_clients(&serde_json::to_string(&vec![c]).unwrap_or_default())?;
    Ok(list.into_iter().next().map(|mut w| {
        w.focused = true;
        w
    }))
}

pub fn list_windows() -> Result<Vec<Window>, PlatformError> {
    let output = Command::new("hyprctl")
        .args(["clients", "-j"])
        .output()
        .map_err(|e| PlatformError::Backend(format!("hyprctl clients failed: {e}")))?;
    if !output.status.success() {
        return Err(PlatformError::Backend(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    parse_hyprctl_clients(&String::from_utf8_lossy(&output.stdout))
}

pub fn focus_window(win: &WindowId) -> Result<(), PlatformError> {
    let arg = format!("address:{}", win.0);
    let status = Command::new("hyprctl")
        .args(["dispatch", "focuswindow", &arg])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| PlatformError::Backend(format!("hyprctl focus failed: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::NotFound(win.0.clone()))
    }
}

pub fn close_window(win: &WindowId, force: bool) -> Result<(), PlatformError> {
    let dispatcher = if force { "killwindow" } else { "closewindow" };
    let arg = format!("address:{}", win.0);
    let status = Command::new("hyprctl")
        .args(["dispatch", dispatcher, &arg])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| PlatformError::Backend(format!("hyprctl {dispatcher} failed: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::NotFound(win.0.clone()))
    }
}

pub fn parse_png_dimensions(bytes: &[u8]) -> (u32, u32) {
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return (w, h);
    }
    (0, 0)
}

pub fn screenshot(target: &Target, windows: &[Window]) -> Result<Image, PlatformError> {
    let now_nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path: PathBuf =
        std::env::temp_dir().join(format!("aanya-grim-{}-{now_nanos}.png", std::process::id()));

    let mut cmd = Command::new("grim");
    match target {
        Target::Screen => {}
        Target::Window(win_id) => {
            let win = windows
                .iter()
                .find(|w| &w.id == win_id)
                .ok_or_else(|| PlatformError::NotFound(win_id.0.clone()))?;
            let geom = format!("{},{} {}x{}", win.x, win.y, win.width, win.height);
            cmd.args(["-g", &geom]);
        }
        Target::Region {
            x,
            y,
            width,
            height,
        } => {
            let geom = format!("{x},{y} {width}x{height}");
            cmd.args(["-g", &geom]);
        }
    }
    cmd.arg(&tmp_path);

    let out = cmd
        .output()
        .map_err(|e| PlatformError::Backend(format!("grim failed: {e}")))?;
    if !out.status.success() {
        let _ = fs::remove_file(&tmp_path);
        return Err(PlatformError::Backend(format!(
            "grim exited with {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        )));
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

pub fn build_wtype_args_for_chord(chord: &str) -> Vec<String> {
    let parts: Vec<&str> = chord
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let mut args = Vec::new();
    let mut mods = Vec::new();
    let last_idx = parts.len() - 1;
    for (i, part) in parts.iter().enumerate() {
        let low = part.to_ascii_lowercase();
        if i < last_idx {
            let m = match low.as_str() {
                "ctrl" | "control" => "ctrl",
                "alt" | "mod1" => "alt",
                "shift" => "shift",
                "super" | "meta" | "win" | "logo" => "logo",
                other => other,
            };
            mods.push(m.to_string());
            args.push("-M".to_string());
            args.push(m.to_string());
        } else {
            let key_name = match low.as_str() {
                "enter" | "return" => "Return",
                "esc" | "escape" => "Escape",
                "tab" => "Tab",
                "space" => "space",
                "backspace" => "BackSpace",
                _ => part,
            };
            args.push("-k".to_string());
            args.push(key_name.to_string());
        }
    }
    for m in mods.into_iter().rev() {
        args.push("-m".to_string());
        args.push(m);
    }
    args
}

pub fn input(ev: &InputEvent) -> Result<(), PlatformError> {
    match ev {
        InputEvent::TypeText { text } => {
            let out = Command::new("wtype")
                .args(["--", text])
                .output()
                .map_err(|e| PlatformError::Backend(format!("wtype failed: {e}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(PlatformError::Backend(
                    String::from_utf8_lossy(&out.stderr).to_string(),
                ))
            }
        }
        InputEvent::KeyPress { key } => {
            let args = build_wtype_args_for_chord(key);
            let out = Command::new("wtype")
                .args(&args)
                .output()
                .map_err(|e| PlatformError::Backend(format!("wtype key failed: {e}")))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(PlatformError::Backend(
                    String::from_utf8_lossy(&out.stderr).to_string(),
                ))
            }
        }
        InputEvent::Click { x, y, button } => {
            let btn_code = match button {
                2 => "0xC1",
                3 => "0xC2",
                _ => "0xC0",
            };
            let move_status = Command::new("ydotool")
                .args([
                    "mousemove",
                    "--absolute",
                    "-x",
                    &x.to_string(),
                    "-y",
                    &y.to_string(),
                ])
                .status();
            let Ok(st) = move_status else {
                return Err(PlatformError::Unsupported(
                    "ydotool not installed for Wayland mouse click",
                ));
            };
            if !st.success() {
                return Err(PlatformError::Backend(
                    "ydotool mousemove failed".to_string(),
                ));
            }
            let click_status = Command::new("ydotool")
                .args(["click", btn_code])
                .status()
                .map_err(|e| PlatformError::Backend(format!("ydotool click failed: {e}")))?;
            if click_status.success() {
                Ok(())
            } else {
                Err(PlatformError::Backend("ydotool click failed".to_string()))
            }
        }
        InputEvent::Scroll { delta_y, .. } => {
            let key = if *delta_y < 0 { "Prior" } else { "Next" };
            let out = Command::new("wtype")
                .args(["-k", key])
                .output()
                .map_err(|e| PlatformError::Backend(format!("wtype scroll failed: {e}")))?;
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
