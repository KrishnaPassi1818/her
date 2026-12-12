pub mod protocol;
pub mod registry;
pub mod server;
pub mod tools;

pub use registry::default_apps_toml_path;
pub use server::DesktopServer;

#[cfg(test)]
mod tests {
    use super::*;
    use aanya_platform::mock::MockBackend;
    use aanya_platform::{AppEntry, AppId, AppSource, Window, WindowId};
    use serde_json::json;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_apps_toml() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("aanya-desktop-test-{nanos}.toml"))
    }

    use std::sync::Mutex;

    fn sample_backend() -> MockBackend {
        MockBackend {
            apps: vec![
                AppEntry {
                    id: AppId("firefox".into()),
                    name: "Firefox".into(),
                    exec: "firefox".into(),
                    categories: vec!["Network".into(), "WebBrowser".into()],
                    source: AppSource::System,
                    generic_name: Some("Web Browser".into()),
                    keywords: vec!["web".into()],
                    terminal: false,
                },
                AppEntry {
                    id: AppId("code".into()),
                    name: "Visual Studio Code".into(),
                    exec: "code".into(),
                    categories: vec!["Development".into(), "IDE".into()],
                    source: AppSource::User,
                    generic_name: Some("Code Editor".into()),
                    keywords: vec!["ide".into()],
                    terminal: false,
                },
            ],
            windows: Mutex::new(vec![Window {
                id: WindowId("0x1".into()),
                title: "fam - VS Code".into(),
                class: "Code".into(),
                workspace: "1".into(),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                focused: true,
                pid: Some(1234),
            }]),
            ..Default::default()
        }
    }

    #[test]
    fn mcp_initialize_and_tools_list_over_handle_request() {
        let apps_path = temp_apps_toml();
        let server = DesktopServer::new(Box::new(sample_backend()), apps_path.clone());

        let init = server.handle_request("initialize", None, json!(1));
        assert!(init.error.is_none());
        assert_eq!(init.result.unwrap()["serverInfo"]["name"], "aanya-desktop");

        let list = server.handle_request("tools/list", None, json!(2));
        let tools = list.result.unwrap()["tools"].as_array().unwrap().clone();
        assert_eq!(tools.len(), 19);
        let _ = fs::remove_file(apps_path);
    }

    #[test]
    fn apps_list_search_open_and_allowlist_enforcement() {
        let apps_path = temp_apps_toml();
        let server = DesktopServer::new(Box::new(sample_backend()), apps_path.clone());

        // 1. Discover & auto-generate apps.toml
        let list_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "apps_list", "arguments": {} })),
            json!(10),
        );
        let text = list_res.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("Firefox"));
        assert!(text.contains("Visual Studio Code"));
        assert!(apps_path.exists());

        // 2. Search
        let search_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "apps_search", "arguments": { "query": "code" } })),
            json!(11),
        );
        let search_text = search_res.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(search_text.contains("Visual Studio Code"));

        // 3. Open allowed app with folder arg
        let open_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "app_open", "arguments": { "app": "code", "files": ["."] } })),
            json!(12),
        );
        let open_val = open_res.result.unwrap();
        assert_eq!(open_val["isError"], false);
        assert!(open_val["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("\"launched\": true"));

        // 4. Block app via apps.toml allowed = false
        let raw = fs::read_to_string(&apps_path).unwrap();
        let blocked = raw.replace(
            "id = \"firefox\"\nname = \"Firefox\"\nlaunch = \"firefox\"\nallowed = true",
            "id = \"firefox\"\nname = \"Firefox\"\nlaunch = \"firefox\"\nallowed = false",
        );
        fs::write(&apps_path, blocked).unwrap();

        let denied_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "app_open", "arguments": { "app": "firefox" } })),
            json!(13),
        );
        let denied_val = denied_res.result.unwrap();
        assert_eq!(denied_val["isError"], true);
        assert!(denied_val["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("PermissionDenied"));

        let _ = fs::remove_file(apps_path);
    }

    #[test]
    fn windows_list_system_info_and_open_url_validation() {
        let apps_path = temp_apps_toml();
        let server = DesktopServer::new(Box::new(sample_backend()), apps_path.clone());

        let win_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "windows_list", "arguments": {} })),
            json!(20),
        );
        assert!(win_res.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("fam - VS Code"));

        let sys_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "system_info", "arguments": {} })),
            json!(21),
        );
        assert!(sys_res.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("mock-host"));

        let bad_url = server.handle_request(
            "tools/call",
            Some(json!({ "name": "open_url", "arguments": { "url": "file:///etc/passwd" } })),
            json!(22),
        );
        assert_eq!(bad_url.result.unwrap()["isError"], true);

        let good_url = server.handle_request(
            "tools/call",
            Some(json!({ "name": "open_url", "arguments": { "url": "https://example.com" } })),
            json!(23),
        );
        assert_eq!(good_url.result.unwrap()["isError"], false);

        let _ = fs::remove_file(apps_path);
    }

    #[test]
    fn safety_rules_and_extended_desktop_tools_work_with_mock_backend() {
        let apps_path = temp_apps_toml();
        let backend = sample_backend();
        {
            let mut procs = backend.processes.lock().unwrap();
            procs.push(aanya_platform::ProcessInfo {
                pid: 4242,
                ppid: 1,
                name: "code".into(),
                cmdline: "code .".into(),
            });
        }
        let server = DesktopServer::new(Box::new(backend), apps_path.clone());

        // 1. type_text without focus_window or window_id fails with no_target_window
        let no_target = server.handle_request(
            "tools/call",
            Some(json!({ "name": "type_text", "arguments": { "text": "hello" } })),
            json!(30),
        );
        let nt_res = no_target.result.unwrap();
        assert_eq!(nt_res["isError"], true);
        assert!(nt_res["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no_target_window"));

        // 2. focus_window then type_text and press_keys succeed
        let focus = server.handle_request(
            "tools/call",
            Some(json!({ "name": "focus_window", "arguments": { "title_contains": "VS Code" } })),
            json!(31),
        );
        assert_eq!(focus.result.unwrap()["isError"], false);

        let typed = server.handle_request(
            "tools/call",
            Some(json!({ "name": "type_text", "arguments": { "text": "Hello fam" } })),
            json!(32),
        );
        assert_eq!(typed.result.unwrap()["isError"], false);

        let keyed = server.handle_request(
            "tools/call",
            Some(json!({ "name": "press_keys", "arguments": { "keys": "ctrl+s" } })),
            json!(33),
        );
        assert_eq!(keyed.result.unwrap()["isError"], false);

        // 3. Caps: >4KB text and >5 keys rejected
        let big_text = "A".repeat(5000);
        let big_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "type_text", "arguments": { "text": big_text } })),
            json!(34),
        );
        assert_eq!(big_res.result.unwrap()["isError"], true);

        let big_chord = server.handle_request(
            "tools/call",
            Some(json!({ "name": "press_keys", "arguments": { "keys": "a+b+c+d+e+f" } })),
            json!(35),
        );
        assert_eq!(big_chord.result.unwrap()["isError"], true);

        // 4. Denylist blocks sudo / sh -c in app_open
        let sudo_res = server.handle_request(
            "tools/call",
            Some(json!({ "name": "app_open", "arguments": { "app": "sudo", "args": ["id"] } })),
            json!(36),
        );
        assert_eq!(sudo_res.result.unwrap()["isError"], true);

        let sh_res = server.handle_request(
            "tools/call",
            Some(
                json!({ "name": "app_open", "arguments": { "app": "bash", "args": ["-c", "id"] } }),
            ),
            json!(37),
        );
        assert_eq!(sh_res.result.unwrap()["isError"], true);

        // 5. clipboard, notify, screenshot, list_processes, kill_process (PID 1 blocked), close_window
        let clip_w = server.handle_request(
            "tools/call",
            Some(json!({ "name": "clipboard_write", "arguments": { "text": "FAM_CLIP" } })),
            json!(38),
        );
        assert_eq!(clip_w.result.unwrap()["isError"], false);
        let clip_r = server.handle_request(
            "tools/call",
            Some(json!({ "name": "clipboard_read", "arguments": {} })),
            json!(39),
        );
        assert!(clip_r.result.unwrap()["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("FAM_CLIP"));

        let notif = server.handle_request(
            "tools/call",
            Some(json!({ "name": "notify", "arguments": { "title": "Build", "body": "Done" } })),
            json!(40),
        );
        assert_eq!(notif.result.unwrap()["isError"], false);

        let tmp_dir = std::env::temp_dir().join(format!("fam-shot-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp_dir);
        let prev_cwd = std::env::current_dir().unwrap();
        let _ = std::env::set_current_dir(&tmp_dir);
        let shot = server.handle_request(
            "tools/call",
            Some(json!({ "name": "screenshot", "arguments": { "target": "screen", "path": "shot.png" } })),
            json!(41),
        );
        let _ = std::env::set_current_dir(prev_cwd);
        assert_eq!(shot.result.unwrap()["isError"], false);
        assert!(tmp_dir.join("shot.png").exists());
        let _ = fs::remove_dir_all(&tmp_dir);

        let kill1 = server.handle_request(
            "tools/call",
            Some(json!({ "name": "kill_process", "arguments": { "pid": 1 } })),
            json!(42),
        );
        assert_eq!(kill1.result.unwrap()["isError"], true);

        let kill_self = server.handle_request(
            "tools/call",
            Some(json!({ "name": "kill_process", "arguments": { "pid": std::process::id() } })),
            json!(43),
        );
        assert_eq!(kill_self.result.unwrap()["isError"], true);

        let close = server.handle_request(
            "tools/call",
            Some(json!({ "name": "close_window", "arguments": { "id": "0x1" } })),
            json!(44),
        );
        assert_eq!(close.result.unwrap()["isError"], false);

        let _ = fs::remove_file(apps_path);
    }
}
