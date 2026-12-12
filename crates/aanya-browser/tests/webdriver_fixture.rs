use aanya_browser::tools::{BrowserDetectTool, BrowserDownloadTool};
use aanya_browser::webdriver::{
    BrowserKind, BrowserSessionManager, detect_browsers, is_allowed_navigation_url,
    is_blocked_download_extension,
};
use aanya_sandbox_core::WorkspaceRoot;
use aanya_tools::{Tool, ToolCtx, ToolError};
use axum::{Router, response::Html, routing::get};
use std::path::Path;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

#[test]
fn browser_security_url_and_download_extension_checks() {
    assert!(is_allowed_navigation_url("http://127.0.0.1:8080/page"));
    assert!(is_allowed_navigation_url("https://example.com"));
    assert!(!is_allowed_navigation_url("file:///etc/passwd"));
    assert!(!is_allowed_navigation_url("javascript:alert(1)"));

    assert!(is_blocked_download_extension(Path::new("payload.sh")));
    assert!(is_blocked_download_extension(Path::new("installer.exe")));
    assert!(!is_blocked_download_extension(Path::new("report.csv")));
}

#[tokio::test]
async fn browser_detect_and_download_confinement_work() {
    let detect = BrowserDetectTool::new();
    let res = detect
        .call(
            ToolCtx {
                cancel: CancellationToken::new(),
            },
            serde_json::json!({}),
        )
        .await;
    assert!(res.is_ok());

    let Ok(tmp) = tempfile::tempdir() else {
        return;
    };
    let Ok(ws) = WorkspaceRoot::open(tmp.path()) else {
        return;
    };
    let mgr = Arc::new(Mutex::new(BrowserSessionManager::new(Arc::new(ws))));
    let dl = BrowserDownloadTool::new(mgr);

    let traversal = dl
        .call(
            ToolCtx {
                cancel: CancellationToken::new(),
            },
            serde_json::json!({ "url": "http://127.0.0.1:1/a.txt", "dest_path": "../escape.txt" }),
        )
        .await;
    assert!(matches!(traversal, Err(ToolError::PermissionDenied(_))));

    let exe = dl
        .call(
            ToolCtx {
                cancel: CancellationToken::new(),
            },
            serde_json::json!({ "url": "http://127.0.0.1:1/run.sh", "dest_path": "run.sh" }),
        )
        .await;
    assert!(matches!(exe, Err(ToolError::PermissionDenied(_))));
}

#[tokio::test]
async fn webdriver_headless_end_to_end_against_local_fixture() {
    let browsers = detect_browsers();
    let Some(target) = browsers.into_iter().find(|b| {
        matches!(
            b.kind,
            BrowserKind::Chromium | BrowserKind::Chrome | BrowserKind::Brave
        ) && b.webdriver.is_some()
    }) else {
        // Chromedriver or Chromium/Chrome/Brave not installed in this environment.
        return;
    };

    let app = Router::new()
        .route(
            "/",
            get(|| async {
                Html(
                    r#"<!doctype html><html><head><title>Aanya Fixture</title></head>
                    <body>
                      <h1 id="heading">Catalog Home</h1>
                      <input id="q" type="text" />
                      <button id="go" onclick="document.getElementById('out').textContent = 'Query: ' + document.getElementById('q').value">Search</button>
                      <div id="out">ready</div>
                      <a id="next" href="/second">Second Page</a>
                    </body></html>"#,
                )
            }),
        )
        .route(
            "/second",
            get(|| async {
                Html(
                    r#"<!doctype html><html><head><title>Second Tab</title></head>
                    <body><p id="p2">Guitar Model X - $499</p></body></html>"#,
                )
            }),
        );

    let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
        return;
    };
    let Ok(addr) = listener.local_addr() else {
        return;
    };
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let base_url = format!("http://{addr}");

    let Ok(tmp) = tempfile::tempdir() else {
        srv.abort();
        return;
    };
    let Ok(ws) = WorkspaceRoot::open(tmp.path()) else {
        srv.abort();
        return;
    };
    let mut mgr = BrowserSessionManager::new(Arc::new(ws));
    let cancel = CancellationToken::new();
    let launched = mgr.launch(Some(target.kind), true, &cancel).await;
    assert!(launched.is_ok(), "WebDriver launch failed: {launched:?}");

    let nav = mgr.navigate(&format!("{base_url}/")).await;
    assert!(
        matches!(nav, Ok(ref s) if s.contains("Aanya Fixture")),
        "{nav:?}"
    );

    let typed = mgr.type_text("#q", "stratocaster", true, false).await;
    assert!(typed.is_ok(), "{typed:?}");
    let clicked = mgr.click("#go").await;
    assert!(clicked.is_ok(), "{clicked:?}");
    let extracted = mgr.extract(Some("#out")).await;
    assert!(
        matches!(extracted, Ok(ref s) if s.contains("Query: stratocaster") && s.contains("<untrusted_web_content>")),
        "{extracted:?}"
    );

    let new_tab = mgr
        .manage_tabs("new", Some(&format!("{base_url}/second")), None)
        .await;
    assert!(
        matches!(new_tab, Ok(ref s) if s.contains("Second Tab")),
        "{new_tab:?}"
    );
    let tab_ext = mgr.extract(Some("#p2")).await;
    assert!(
        matches!(tab_ext, Ok(ref s) if s.contains("Guitar Model X")),
        "{tab_ext:?}"
    );

    let shot = mgr.screenshot("page.png").await;
    assert!(shot.is_ok(), "{shot:?}");
    assert!(tmp.path().join("page.png").is_file());

    mgr.shutdown().await;
    srv.abort();
}
