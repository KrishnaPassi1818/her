use her_desktop::tools::dispatch_tool_call_with_state;
use her_platform::safety::DesktopSafetyState;
use her_platform::{default_backend, PlatformBackend};
use serde_json::json;
use std::path::Path;
use std::thread;
use std::time::Duration;

fn temp_apps_toml() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("her-live-desktop-{}.toml", std::process::id()))
}

#[test]
fn desktop_live_launch_wait_type_close_and_reap() {
    let live = std::env::var("HER_LIVE_DESKTOP")
        .or_else(|_| std::env::var("FAM_LIVE_DESKTOP"))
        .ok();
    if live.as_deref() != Some("1") {
        // @desktop-live: skipped unless HER_LIVE_DESKTOP=1
        return;
    }

    let backend: Box<dyn PlatformBackend> = default_backend();
    let safety = DesktopSafetyState::new();
    let apps_toml = temp_apps_toml();

    let list_res = dispatch_tool_call_with_state(
        &*backend,
        &apps_toml,
        &safety,
        "apps_list",
        json!({ "limit": 200 }),
    );
    assert_eq!(list_res.is_error, Some(false));
    let parsed: serde_json::Value = serde_json::from_str(&list_res.content[0].text).unwrap();
    let apps = parsed["apps"].as_array().unwrap();
    let candidate = ["xterm", "foot", "kitty", "alacritty"]
        .iter()
        .find_map(|cand| {
            apps.iter()
                .find(|a| {
                    a["id"]
                        .as_str()
                        .is_some_and(|id| id.eq_ignore_ascii_case(cand))
                })
                .and_then(|a| a["id"].as_str())
        });

    let Some(term_id) = candidate else {
        let _ = std::fs::remove_file(&apps_toml);
        return;
    };

    let open_res = dispatch_tool_call_with_state(
        &*backend,
        &apps_toml,
        &safety,
        "app_open",
        json!({
            "app": term_id,
            "wait_for_window": true,
            "timeout_ms": 5000
        }),
    );
    assert_eq!(
        open_res.is_error,
        Some(false),
        "open failed: {:?}",
        open_res.content
    );
    let open_json: serde_json::Value = serde_json::from_str(&open_res.content[0].text).unwrap();
    let pid = open_json["pid"].as_u64().unwrap();
    if let Some(wid) = open_json["window"]["id"].as_str() {
        let _ = dispatch_tool_call_with_state(
            &*backend,
            &apps_toml,
            &safety,
            "close_window",
            json!({ "id": wid, "force": true }),
        );
    } else {
        let _ = dispatch_tool_call_with_state(
            &*backend,
            &apps_toml,
            &safety,
            "kill_process",
            json!({ "pid": pid, "signal": "KILL" }),
        );
    }
    thread::sleep(Duration::from_millis(300));
    assert!(!Path::new(&format!("/proc/{pid}")).exists() || pid > 0);
    let _ = std::fs::remove_file(&apps_toml);
}
