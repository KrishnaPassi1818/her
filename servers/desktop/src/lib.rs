pub mod protocol;
pub mod registry;
pub mod server;
pub mod tools;

pub use registry::default_apps_toml_path;
pub use server::DesktopServer;

#[cfg(test)]
mod tests {
    use super::*;
    use fam_platform::mock::MockBackend;
    use fam_platform::{AppEntry, AppId, AppSource, Window, WindowId};
    use serde_json::json;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_apps_toml() -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("fam-desktop-test-{nanos}.toml"))
    }

    fn sample_backend() -> MockBackend {
        MockBackend {
            apps: vec![
                AppEntry {
                    id: AppId("firefox".into()),
                    name: "Firefox".into(),
                    exec: "firefox".into(),
                    categories: vec!["Network".into(), "WebBrowser".into()],
                    source: AppSource::System,
                },
                AppEntry {
                    id: AppId("code".into()),
                    name: "Visual Studio Code".into(),
                    exec: "code".into(),
                    categories: vec!["Development".into(), "IDE".into()],
                    source: AppSource::User,
                },
            ],
            windows: vec![Window {
                id: WindowId("0x1".into()),
                title: "fam - VS Code".into(),
                class: "Code".into(),
                workspace: "1".into(),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                focused: true,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn mcp_initialize_and_tools_list_over_handle_request() {
        let apps_path = temp_apps_toml();
        let server = DesktopServer::new(Box::new(sample_backend()), apps_path.clone());

        let init = server.handle_request("initialize", None, json!(1));
        assert!(init.error.is_none());
        assert_eq!(init.result.unwrap()["serverInfo"]["name"], "fam-desktop");

        let list = server.handle_request("tools/list", None, json!(2));
        let tools = list.result.unwrap()["tools"].as_array().unwrap().clone();
        assert_eq!(tools.len(), 6);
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
}
