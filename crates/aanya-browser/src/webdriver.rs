//! `thirtyfour` WebDriver-based browser automation with isolated profiles and provider adapters.

use crate::{
    MAX_BROWSER_OUTPUT_CHARS, bound_browser_output, is_destructive_control, resolve_anarc_command,
    wrap_untrusted_web_output,
};
use aanya_sandbox_core::{SafePath, WorkspaceRoot};
use serde::{Deserialize, Serialize};
use std::net::TcpListener;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tempfile::TempDir;
use thirtyfour::common::capabilities::chromium::ChromiumLikeCapabilities;
use thirtyfour::prelude::{By, DesiredCapabilities, WebDriver, WebElement};
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

/// Supported browser adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserKind {
    Chrome,
    Chromium,
    Brave,
    Anarc,
}

impl BrowserKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Chromium => "chromium",
            Self::Brave => "brave",
            Self::Anarc => "anarc",
        }
    }
}

/// Detected browser installation and matching automation driver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedBrowser {
    pub kind: BrowserKind,
    pub executable: String,
    pub webdriver: Option<String>,
}

/// Dangerous executable file extensions blocked from unapproved browser downloads.
const BLOCKED_DOWNLOAD_EXTENSIONS: &[&str] = &[
    "exe", "msi", "bat", "cmd", "sh", "bash", "zsh", "bin", "run", "appimage", "deb", "rpm", "pkg",
    "dmg", "ps1", "vbs", "scr",
];

fn lookup_on_path(name: &str, path_env: Option<&std::ffi::OsStr>) -> Option<String> {
    let paths = path_env?;
    for dir in std::env::split_paths(paths) {
        let full = dir.join(name);
        if full.is_file() {
            return Some(full.to_string_lossy().into_owned());
        }
    }
    None
}

fn find_first_binary(candidates: &[&str]) -> Option<String> {
    let path_env = std::env::var_os("PATH");
    for cand in candidates {
        let p = Path::new(cand);
        if p.is_absolute() && p.is_file() {
            return Some((*cand).to_owned());
        }
        if let Some(found) = lookup_on_path(cand, path_env.as_deref()) {
            return Some(found);
        }
    }
    None
}

/// Detects installed Chrome, Chromium, Brave, `chromedriver`, and `anarc-ctl`.
#[must_use]
pub fn detect_browsers() -> Vec<DetectedBrowser> {
    let chromedriver = find_first_binary(&["chromedriver", "/usr/bin/chromedriver"]);
    let mut found = Vec::new();

    if let Some(exe) = find_first_binary(&[
        "google-chrome",
        "google-chrome-stable",
        "/usr/bin/google-chrome",
    ]) {
        found.push(DetectedBrowser {
            kind: BrowserKind::Chrome,
            executable: exe,
            webdriver: chromedriver.clone(),
        });
    }
    if let Some(exe) = find_first_binary(&[
        "chromium",
        "chromium-browser",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ]) {
        found.push(DetectedBrowser {
            kind: BrowserKind::Chromium,
            executable: exe,
            webdriver: chromedriver.clone(),
        });
    }
    if let Some(exe) = find_first_binary(&[
        "brave",
        "brave-browser",
        "/usr/bin/brave",
        "/usr/bin/brave-browser",
    ]) {
        found.push(DetectedBrowser {
            kind: BrowserKind::Brave,
            executable: exe,
            webdriver: chromedriver,
        });
    }
    if let Some(anarc) = resolve_anarc_command(None) {
        found.push(DetectedBrowser {
            kind: BrowserKind::Anarc,
            executable: anarc,
            webdriver: None,
        });
    }
    found
}

/// Checks whether a destination filename is safe to download into the workspace.
#[must_use]
pub fn is_blocked_download_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            let low = ext.to_ascii_lowercase();
            BLOCKED_DOWNLOAD_EXTENSIONS.contains(&low.as_str())
        })
}

/// Checks whether an arbitrary URL is permitted (HTTP/HTTPS only; blocks `file://` local exfiltration).
#[must_use]
pub fn is_allowed_navigation_url(raw: &str) -> bool {
    let trimmed = raw.trim().to_ascii_lowercase();
    trimmed.starts_with("http://") || trimmed.starts_with("https://")
}

/// Managed `thirtyfour` `WebDriver` session backed by a dedicated temporary automation profile.
pub struct BrowserSessionManager {
    workspace: std::sync::Arc<WorkspaceRoot>,
    driver: Option<WebDriver>,
    chromedriver: Option<Child>,
    profile_dir: Option<TempDir>,
    browser_kind: Option<BrowserKind>,
    http: reqwest::Client,
}

fn build_isolated_chrome_caps(
    executable: &str,
    profile_path: &Path,
    headless: bool,
) -> Result<thirtyfour::ChromeCapabilities, String> {
    let mut caps = DesiredCapabilities::chrome();
    caps.set_binary(executable)
        .map_err(|e| format!("failed to set browser binary: {e}"))?;
    let profile_arg = format!("--user-data-dir={}", profile_path.display());
    for arg in [
        profile_arg.as_str(),
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-dev-shm-usage",
    ] {
        caps.add_arg(arg)
            .map_err(|e| format!("failed to add browser arg {arg}: {e}"))?;
    }
    if headless {
        caps.add_arg("--headless=new")
            .map_err(|e| format!("failed to set headless flag: {e}"))?;
        caps.add_arg("--disable-gpu")
            .map_err(|e| format!("failed to set disable-gpu flag: {e}"))?;
    }
    Ok(caps)
}

async fn spawn_chromedriver_ready(
    driver_bin: &str,
    http: &reqwest::Client,
    cancel: &CancellationToken,
) -> Result<(Child, String), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("failed to allocate WebDriver port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("failed to read WebDriver port: {e}"))?
        .port();
    drop(listener);

    let mut child = Command::new(driver_bin)
        .arg(format!("--port={port}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("failed to start chromedriver '{driver_bin}': {e}"))?;

    let endpoint = format!("http://127.0.0.1:{port}");
    let status_url = format!("{endpoint}/status");
    for _ in 0..50 {
        if cancel.is_cancelled() {
            let _ = child.kill().await;
            return Err("browser launch cancelled".to_owned());
        }
        if let Ok(resp) = http.get(&status_url).send().await
            && resp.status().is_success()
        {
            return Ok((child, endpoint));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = child.kill().await;
    Err(format!("chromedriver did not become ready at {endpoint}"))
}

impl BrowserSessionManager {
    /// Creates a new idle browser session manager bound to `workspace` for safe downloads/screenshots.
    pub fn new(workspace: std::sync::Arc<WorkspaceRoot>) -> Self {
        Self {
            workspace,
            driver: None,
            chromedriver: None,
            profile_dir: None,
            browser_kind: None,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .build()
                .unwrap_or_default(),
        }
    }

    pub fn workspace(&self) -> &WorkspaceRoot {
        &self.workspace
    }

    /// Launches a browser using a dedicated temporary profile via local `chromedriver`.
    pub async fn launch(
        &mut self,
        preferred: Option<BrowserKind>,
        headless: bool,
        cancel: &CancellationToken,
    ) -> Result<DetectedBrowser, String> {
        if cancel.is_cancelled() {
            return Err("browser launch cancelled".to_owned());
        }
        self.shutdown().await;

        let detected = detect_browsers();
        let target = if let Some(pref) = preferred {
            detected
                .into_iter()
                .find(|b| b.kind == pref)
                .ok_or_else(|| format!("requested browser '{}' is not installed", pref.as_str()))?
        } else {
            detected
                .into_iter()
                .find(|b| {
                    matches!(
                        b.kind,
                        BrowserKind::Chrome | BrowserKind::Chromium | BrowserKind::Brave
                    )
                })
                .ok_or_else(|| {
                    "no WebDriver-capable browser (Chrome/Chromium/Brave) found".to_owned()
                })?
        };

        if target.kind == BrowserKind::Anarc {
            return Err(
                "ANARC uses the MCP adapter (`anarc-ctl mcp`) rather than WebDriver launch"
                    .to_owned(),
            );
        }
        let driver_bin = target.webdriver.clone().ok_or_else(|| {
            format!(
                "`chromedriver` binary not found for {} ({})",
                target.kind.as_str(),
                target.executable
            )
        })?;

        let (mut child, endpoint) =
            spawn_chromedriver_ready(&driver_bin, &self.http, cancel).await?;
        let profile_dir =
            TempDir::new().map_err(|e| format!("failed to create dedicated profile dir: {e}"))?;
        let caps = build_isolated_chrome_caps(&target.executable, profile_dir.path(), headless)?;

        let driver = tokio::select! {
            biased;
            () = cancel.cancelled() => {
                let _ = child.kill().await;
                return Err("browser launch cancelled".to_owned());
            }
            res = WebDriver::new(&endpoint, caps) => {
                match res {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = child.kill().await;
                        return Err(format!("WebDriver session creation failed: {e}"));
                    }
                }
            }
        };

        let _ = driver.set_page_load_timeout(Duration::from_secs(25)).await;
        self.driver = Some(driver);
        self.chromedriver = Some(child);
        self.profile_dir = Some(profile_dir);
        self.browser_kind = Some(target.kind);
        Ok(target)
    }

    fn require_driver(&self) -> Result<&WebDriver, String> {
        self.driver.as_ref().ok_or_else(|| {
            "No active WebDriver browser session. Call `browser_launch` first.".to_owned()
        })
    }

    /// Finds an element with bounded retry on stale element / transient DOM load errors.
    async fn find_with_retry(&self, selector: &str) -> Result<WebElement, String> {
        let driver = self.require_driver()?;
        let mut last_err = String::new();
        for attempt in 0..4 {
            match driver.find(By::Css(selector)).await {
                Ok(elem) => return Ok(elem),
                Err(err) => {
                    last_err = err.to_string();
                    if attempt < 3 {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                    }
                }
            }
        }
        Err(format!("element '{selector}' not found: {last_err}"))
    }

    pub async fn navigate(&self, url: &str) -> Result<String, String> {
        if !is_allowed_navigation_url(url) {
            return Err(format!(
                "Refused navigation to unsupported/non-HTTP URL '{url}'. Only http:// and https:// are allowed."
            ));
        }
        let driver = self.require_driver()?;
        driver
            .goto(url)
            .await
            .map_err(|e| format!("navigation failed: {e}"))?;
        let title = driver.title().await.unwrap_or_default();
        let current = driver
            .current_url()
            .await
            .map_or_else(|_| url.to_owned(), |u| u.to_string());
        Ok(serde_json::json!({
            "ok": true,
            "url": current,
            "title": title,
        })
        .to_string())
    }

    pub async fn manage_tabs(
        &self,
        action: &str,
        url: Option<&str>,
        index: Option<usize>,
    ) -> Result<String, String> {
        let driver = self.require_driver()?;
        match action {
            "list" => {
                let handles = driver
                    .windows()
                    .await
                    .map_err(|e| format!("failed to list tabs: {e}"))?;
                let active = driver.window().await.ok();
                let mut tabs = Vec::new();
                for (i, h) in handles.iter().enumerate() {
                    let is_active = active.as_ref().is_some_and(|a| a == h);
                    tabs.push(serde_json::json!({
                        "index": i,
                        "handle": format!("{h:?}"),
                        "active": is_active,
                    }));
                }
                Ok(serde_json::json!({ "tabs": tabs }).to_string())
            }
            "new" => {
                let handle = driver
                    .new_tab()
                    .await
                    .map_err(|e| format!("failed to open new tab: {e}"))?;
                driver
                    .switch_to_window(handle)
                    .await
                    .map_err(|e| format!("failed to switch to new tab: {e}"))?;
                if let Some(target_url) = url {
                    return self.navigate(target_url).await;
                }
                Ok(serde_json::json!({ "ok": true, "opened": true }).to_string())
            }
            "switch" => {
                let handles = driver
                    .windows()
                    .await
                    .map_err(|e| format!("failed to list tabs: {e}"))?;
                let idx = index.unwrap_or(0);
                let target = handles.get(idx).cloned().ok_or_else(|| {
                    format!("tab index {idx} out of range (open={})", handles.len())
                })?;
                driver
                    .switch_to_window(target)
                    .await
                    .map_err(|e| format!("failed to switch tab: {e}"))?;
                let cur = driver.current_url().await.map_or_default(|u| u.to_string());
                let title = driver.title().await.unwrap_or_default();
                Ok(
                    serde_json::json!({ "ok": true, "index": idx, "url": cur, "title": title })
                        .to_string(),
                )
            }
            "close" => {
                driver
                    .close_window()
                    .await
                    .map_err(|e| format!("failed to close tab: {e}"))?;
                if let Ok(handles) = driver.windows().await
                    && let Some(first) = handles.first().cloned()
                {
                    let _ = driver.switch_to_window(first).await;
                }
                Ok(serde_json::json!({ "ok": true, "closed": true }).to_string())
            }
            other => Err(format!("unsupported tab action '{other}'")),
        }
    }

    pub async fn click(&self, selector: &str) -> Result<String, String> {
        let mut last_err = String::new();
        for attempt in 0..3 {
            let elem = self.find_with_retry(selector).await?;
            let label = elem.text().await.unwrap_or_default();
            if is_destructive_control(&label) {
                return Err(format!(
                    "G5 guard blocked clicking potentially destructive control '{label}'"
                ));
            }
            match elem.click().await {
                Ok(()) => {
                    let url = self
                        .require_driver()?
                        .current_url()
                        .await
                        .map_or_default(|u| u.to_string());
                    return Ok(serde_json::json!({
                        "ok": true,
                        "clicked": selector,
                        "url": url,
                    })
                    .to_string());
                }
                Err(e) if attempt < 2 && e.to_string().to_ascii_lowercase().contains("stale") => {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                }
                Err(e) => {
                    last_err = e.to_string();
                    break;
                }
            }
        }
        Err(format!("click on '{selector}' failed: {last_err}"))
    }

    pub async fn type_text(
        &self,
        selector: &str,
        text: &str,
        clear_first: bool,
        submit: bool,
    ) -> Result<String, String> {
        let elem = self.find_with_retry(selector).await?;
        if clear_first {
            let _ = elem.clear().await;
        }
        elem.send_keys(text)
            .await
            .map_err(|e| format!("failed to type into '{selector}': {e}"))?;
        if submit {
            elem.send_keys(thirtyfour::Key::Enter)
                .await
                .map_err(|e| format!("failed to submit '{selector}': {e}"))?;
        }
        Ok(serde_json::json!({
            "ok": true,
            "selector": selector,
            "typed_chars": text.chars().count(),
            "submitted": submit,
        })
        .to_string())
    }

    pub async fn search_elements(&self, query: &str) -> Result<String, String> {
        let driver = self.require_driver()?;
        let matches = driver
            .find_all(By::Css(
                "a, button, input, select, textarea, h1, h2, h3, li, tr",
            ))
            .await
            .map_err(|e| format!("element search failed: {e}"))?;
        let q_low = query.to_ascii_lowercase();
        let mut out = Vec::new();
        for elem in matches.into_iter().take(120) {
            let text = elem.text().await.unwrap_or_default();
            let id_attr = elem.attr("id").await.ok().flatten().unwrap_or_default();
            let name_attr = elem.attr("name").await.ok().flatten().unwrap_or_default();
            let href = elem.attr("href").await.ok().flatten().unwrap_or_default();
            let hay = format!("{text} {id_attr} {name_attr} {href}").to_ascii_lowercase();
            if q_low.is_empty() || hay.contains(&q_low) {
                let tag = elem.tag_name().await.unwrap_or_else(|_| "el".to_owned());
                out.push(serde_json::json!({
                    "tag": tag,
                    "id": id_attr,
                    "name": name_attr,
                    "href": href,
                    "text": text.chars().take(180).collect::<String>(),
                }));
                if out.len() >= 25 {
                    break;
                }
            }
        }
        let raw = serde_json::json!({ "matches": out }).to_string();
        let (bounded, _) = bound_browser_output(&raw, MAX_BROWSER_OUTPUT_CHARS);
        Ok(wrap_untrusted_web_output(&bounded))
    }

    pub async fn extract(&self, selector: Option<&str>) -> Result<String, String> {
        let driver = self.require_driver()?;
        let url = driver.current_url().await.map_or_default(|u| u.to_string());
        let title = driver.title().await.unwrap_or_default();
        let body_text = if let Some(sel) = selector.filter(|s| !s.trim().is_empty()) {
            self.find_with_retry(sel)
                .await?
                .text()
                .await
                .map_err(|e| format!("extract text failed: {e}"))?
        } else {
            driver
                .find(By::Css("body"))
                .await
                .map_err(|e| format!("failed to locate body: {e}"))?
                .text()
                .await
                .map_err(|e| format!("failed to read body text: {e}"))?
        };
        let combined = format!("URL: {url}\nTitle: {title}\n\n{body_text}");
        let (bounded, _) = bound_browser_output(&combined, MAX_BROWSER_OUTPUT_CHARS);
        Ok(wrap_untrusted_web_output(&bounded))
    }

    pub async fn screenshot(&self, rel_path: &str) -> Result<String, String> {
        let sp = SafePath::parse_in_root(self.workspace.root_path(), rel_path)
            .map_err(|e| format!("invalid screenshot path: {e}"))?;
        let driver = self.require_driver()?;
        let bytes = tokio::time::timeout(Duration::from_secs(6), driver.screenshot_as_png())
            .await
            .map_err(|_| "screenshot capture timed out after 6s".to_owned())?
            .map_err(|e| format!("screenshot capture failed: {e}"))?;
        self.workspace
            .write(&sp, &bytes)
            .map_err(|e| format!("failed to write screenshot: {e}"))?;
        Ok(serde_json::json!({
            "ok": true,
            "path": rel_path,
            "bytes": bytes.len(),
        })
        .to_string())
    }

    pub async fn download(&self, url: &str, dest_rel: &str) -> Result<String, String> {
        if !is_allowed_navigation_url(url) {
            return Err(format!("Refused non-HTTP download URL '{url}'"));
        }
        let sp = SafePath::parse_in_root(self.workspace.root_path(), dest_rel)
            .map_err(|e| format!("invalid download path: {e}"))?;
        if is_blocked_download_extension(sp.as_path()) {
            return Err(format!(
                "Blocked executable or high-risk file download extension for '{dest_rel}'"
            ));
        }
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| format!("download failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("download failed with HTTP {}", resp.status()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("failed reading download body: {e}"))?;
        self.workspace
            .write(&sp, &bytes)
            .map_err(|e| format!("failed saving download: {e}"))?;
        Ok(serde_json::json!({
            "ok": true,
            "path": dest_rel,
            "bytes": bytes.len(),
        })
        .to_string())
    }

    pub async fn shutdown(&mut self) {
        if let Some(driver) = self.driver.take() {
            let _ = driver.quit().await;
        }
        if let Some(mut child) = self.chromedriver.take() {
            let _ = child.kill().await;
        }
        self.profile_dir = None;
        self.browser_kind = None;
    }
}

impl Drop for BrowserSessionManager {
    fn drop(&mut self) {
        // Avoid triggering SessionHandle's sync Drop block if we can kill driver process cleanly.
        if let Some(mut child) = self.chromedriver.take() {
            let _ = child.start_kill();
        }
    }
}
