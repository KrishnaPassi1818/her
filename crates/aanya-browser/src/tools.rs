//! Native `aanya-tools::Tool` wrappers for `thirtyfour` `WebDriver` browser automation.

use crate::webdriver::{BrowserKind, BrowserSessionManager, detect_browsers};
use aanya_sandbox_core::WorkspaceRoot;
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use aanya_types::{TaintLevel, Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use serde::Deserialize;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Canonical native `WebDriver` browser tool names registered by [`register_webdriver_browser_tools`].
#[must_use]
pub const fn webdriver_tool_names() -> &'static [&'static str] {
    &[
        "browser.detect",
        "browser.launch",
        "browser.tabs",
        "browser.navigate",
        "browser.search",
        "browser.click",
        "browser.type",
        "browser.extract",
        "browser.screenshot",
        "browser.download",
    ]
}

fn make_spec(
    name: &str,
    alias: &str,
    description: &str,
    tier: Tier,
    read_only: bool,
    tainted: bool,
    schema: serde_json::Value,
) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        alias: alias.to_owned(),
        description: description.to_owned(),
        short_description: None,
        input_schema: schema,
        annotations: ToolAnnotations {
            read_only_hint: Some(read_only),
            destructive_hint: Some(false),
            idempotent_hint: Some(read_only),
            open_world_hint: Some(true),
        },
        category: "browser".to_owned(),
        tool_group: None,
        tainted_output: Some(tainted),
        tier,
        timeout_ms: 30_000,
    }
}

/// Registers all 10 `WebDriver` browser tools sharing one managed isolated browser session.
pub fn register_webdriver_browser_tools(
    registry: &mut ToolRegistry,
    workspace: Arc<WorkspaceRoot>,
) {
    register_webdriver_browser_tools_with_options(registry, workspace, false);
}

/// Same as [`register_webdriver_browser_tools`], optionally forcing headless browser launches (e.g. CI/benchmarks).
pub fn register_webdriver_browser_tools_with_options(
    registry: &mut ToolRegistry,
    workspace: Arc<WorkspaceRoot>,
    force_headless: bool,
) {
    let mgr = Arc::new(Mutex::new(BrowserSessionManager::new(workspace)));
    registry.register(Arc::new(BrowserDetectTool::new()));
    registry.register(Arc::new(BrowserLaunchTool::new(
        Arc::clone(&mgr),
        force_headless,
    )));
    registry.register(Arc::new(BrowserTabsTool::new(Arc::clone(&mgr))));
    registry.register(Arc::new(BrowserNavigateTool::new(Arc::clone(&mgr))));
    registry.register(Arc::new(BrowserSearchTool::new(Arc::clone(&mgr))));
    registry.register(Arc::new(BrowserClickTool::new(Arc::clone(&mgr))));
    registry.register(Arc::new(BrowserTypeTool::new(Arc::clone(&mgr))));
    registry.register(Arc::new(BrowserExtractTool::new(Arc::clone(&mgr))));
    registry.register(Arc::new(BrowserScreenshotTool::new(Arc::clone(&mgr))));
    registry.register(Arc::new(BrowserDownloadTool::new(mgr)));
}

pub struct BrowserDetectTool {
    spec: ToolSpec,
}

impl BrowserDetectTool {
    #[must_use]
    pub fn new() -> Self {
        Self {
            spec: make_spec(
                "browser.detect",
                "browser_detect",
                "Detect installed browsers (Chrome, Chromium, Brave, ANARC) and chromedriver availability",
                Tier::ReadOnly,
                true,
                false,
                serde_json::json!({ "type": "object", "properties": {} }),
            ),
        }
    }
}

impl Default for BrowserDetectTool {
    fn default() -> Self {
        Self::new()
    }
}

impl Tool for BrowserDetectTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        _input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let browsers = detect_browsers();
            let body = serde_json::to_string_pretty(&browsers)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput {
                content: body,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserLaunchTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    force_headless: bool,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct LaunchArgs {
    browser: Option<BrowserKind>,
    #[serde(default = "default_true")]
    headless: bool,
}

const fn default_true() -> bool {
    true
}

impl BrowserLaunchTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>, force_headless: bool) -> Self {
        Self {
            mgr,
            force_headless,
            spec: make_spec(
                "browser.launch",
                "browser_launch",
                "Launch a dedicated isolated browser automation profile via WebDriver",
                Tier::WorkspaceWrite,
                false,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "browser": { "type": "string", "enum": ["chrome", "chromium", "brave"] },
                        "headless": { "type": "boolean", "default": true }
                    }
                }),
            ),
        }
    }
}

impl Tool for BrowserLaunchTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: LaunchArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mut mgr = self.mgr.lock().await;
            let headless = self.force_headless || args.headless;
            let launched = mgr
                .launch(args.browser, headless, &ctx.cancel)
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content: serde_json::to_string(&launched)
                    .map_err(|e| ToolError::Execution(e.to_string()))?,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserTabsTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct TabsArgs {
    #[serde(default = "default_list")]
    action: String,
    url: Option<String>,
    index: Option<usize>,
}

fn default_list() -> String {
    "list".to_owned()
}

impl BrowserTabsTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.tabs",
                "browser_tabs_manage",
                "List, open, switch, or close tabs in the WebDriver browser session",
                Tier::ReadOnly,
                true,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["list", "new", "switch", "close"], "default": "list" },
                        "url": { "type": "string" },
                        "index": { "type": "integer", "minimum": 0 }
                    }
                }),
            ),
        }
    }
}

impl Tool for BrowserTabsTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: TabsArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .manage_tabs(&args.action, args.url.as_deref(), args.index)
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserNavigateTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct NavigateArgs {
    url: String,
}

impl BrowserNavigateTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.navigate",
                "browser_navigate",
                "Navigate the WebDriver browser tab to an HTTP/HTTPS URL",
                Tier::WorkspaceWrite,
                false,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": { "url": { "type": "string" } },
                    "required": ["url"]
                }),
            ),
        }
    }
}

impl Tool for BrowserNavigateTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: NavigateArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .navigate(&args.url)
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content,
                taint: TaintLevel::LocalOnly,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserSearchTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct SearchArgs {
    query: String,
}

impl BrowserSearchTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.search",
                "browser_search",
                "Search interactive buttons/links/inputs on the current page (use browser_extract to read visible page text)",
                Tier::ReadOnly,
                true,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": { "query": { "type": "string" } },
                    "required": ["query"]
                }),
            ),
        }
    }
}

impl Tool for BrowserSearchTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: SearchArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .search_elements(&args.query)
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content,
                taint: TaintLevel::LocalOnly,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserClickTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct ClickArgs {
    selector: String,
}

impl BrowserClickTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.click",
                "browser_click",
                "Click a DOM element matching a CSS selector (with stale-element retry and G5 guard)",
                Tier::WorkspaceWrite,
                false,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": { "selector": { "type": "string" } },
                    "required": ["selector"]
                }),
            ),
        }
    }
}

impl Tool for BrowserClickTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: ClickArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .click(&args.selector)
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content,
                taint: TaintLevel::LocalOnly,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserTypeTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct TypeArgs {
    selector: String,
    text: String,
    #[serde(default = "default_true")]
    clear_first: bool,
    #[serde(default)]
    submit: bool,
}

impl BrowserTypeTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.type",
                "browser_type",
                "Type text into an input/textarea element matching a CSS selector",
                Tier::WorkspaceWrite,
                false,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "selector": { "type": "string" },
                        "text": { "type": "string" },
                        "clear_first": { "type": "boolean", "default": true },
                        "submit": { "type": "boolean", "default": false }
                    },
                    "required": ["selector", "text"]
                }),
            ),
        }
    }
}

impl Tool for BrowserTypeTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: TypeArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .type_text(&args.selector, &args.text, args.clear_first, args.submit)
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content,
                taint: TaintLevel::LocalOnly,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserExtractTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct ExtractArgs {
    selector: Option<String>,
}

impl BrowserExtractTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.extract",
                "browser_extract",
                "Extract bounded visible text from the current webpage (wrapped as untrusted data)",
                Tier::ReadOnly,
                true,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": { "selector": { "type": "string" } }
                }),
            ),
        }
    }
}

impl Tool for BrowserExtractTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: ExtractArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .extract(args.selector.as_deref())
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content,
                taint: TaintLevel::LocalOnly,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserScreenshotTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct ScreenshotArgs {
    path: String,
}

impl BrowserScreenshotTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.screenshot",
                "browser_screenshot",
                "Capture a PNG screenshot of the WebDriver browser viewport inside the workspace",
                Tier::WorkspaceWrite,
                false,
                false,
                serde_json::json!({
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }),
            ),
        }
    }
}

impl Tool for BrowserScreenshotTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: ScreenshotArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .screenshot(&args.path)
                .await
                .map_err(ToolError::Execution)?;
            Ok(ToolOutput {
                content,
                ..Default::default()
            })
        })
    }
}

pub struct BrowserDownloadTool {
    mgr: Arc<Mutex<BrowserSessionManager>>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct DownloadArgs {
    url: String,
    dest_path: String,
}

impl BrowserDownloadTool {
    pub fn new(mgr: Arc<Mutex<BrowserSessionManager>>) -> Self {
        Self {
            mgr,
            spec: make_spec(
                "browser.download",
                "browser_download",
                "Download a non-executable file from HTTP/HTTPS into a workspace-confined path",
                Tier::PromptWrite,
                false,
                true,
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "url": { "type": "string" },
                        "dest_path": { "type": "string" }
                    },
                    "required": ["url", "dest_path"]
                }),
            ),
        }
    }
}

impl Tool for BrowserDownloadTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: DownloadArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let mgr = self.mgr.lock().await;
            let content = mgr
                .download(&args.url, &args.dest_path)
                .await
                .map_err(|e| {
                    if e.contains("Blocked executable") || e.contains("invalid download path") {
                        ToolError::PermissionDenied(e)
                    } else {
                        ToolError::Execution(e)
                    }
                })?;
            Ok(ToolOutput {
                content,
                taint: TaintLevel::LocalOnly,
                ..Default::default()
            })
        })
    }
}
