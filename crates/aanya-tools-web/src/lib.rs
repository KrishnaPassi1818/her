//! Web fetch (untrusted-delimited) and allowlist-gated `http_request` (`R-P4-06`).

use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use aanya_types::{TaintLevel, Tier, ToolAnnotations, ToolSpec};
use futures::future::BoxFuture;
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use std::sync::LazyLock;

static TAG_RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"<[^>]+>").ok());

/// Strips HTML tags and wraps extracted text in `<untrusted_web_content>` delimiters.
pub fn html_to_untrusted_markdown(html: &str) -> String {
    let text = TAG_RE.as_ref().map_or_else(
        || html.to_owned(),
        |re| re.replace_all(html, " ").into_owned(),
    );
    let collapsed: Vec<&str> = text.split_whitespace().collect();
    format!(
        "<untrusted_web_content>\n{}\n</untrusted_web_content>",
        collapsed.join(" ")
    )
}

pub fn is_host_allowed(url: &str, allowlist: &[String]) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if host == "localhost" || host == "127.0.0.1" || host == "::1" {
        return true;
    }
    allowlist.iter().any(|allowed| allowed == host)
}

pub struct HttpRequestTool {
    client: Client,
    allowlist: Vec<String>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct HttpArgs {
    url: String,
}

impl HttpRequestTool {
    pub fn new(allowlist: Vec<String>) -> Self {
        Self {
            client: Client::new(),
            allowlist,
            spec: ToolSpec {
                name: "web.http_request".to_owned(),
                alias: "web_http_request".to_owned(),
                description: "Fetch URL (localhost by default, external hosts require allowlist)"
                    .to_owned(),
                short_description: None,
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": { "url": { "type": "string" } },
                    "required": ["url"]
                }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(true),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(true),
                    open_world_hint: Some(true),
                },
                category: "web".to_owned(),
                tool_group: None,
                tainted_output: Some(true),
                tier: Tier::ReadOnly,
                timeout_ms: 15_000,
            },
        }
    }
}

impl Tool for HttpRequestTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: HttpArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            if !is_host_allowed(&args.url, &self.allowlist) {
                return Err(ToolError::PermissionDenied(format!(
                    "Host not in HTTP allowlist: {}",
                    args.url
                )));
            }
            let body = self
                .client
                .get(&args.url)
                .send()
                .await
                .map_err(|e| ToolError::Execution(e.to_string()))?
                .text()
                .await
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            Ok(ToolOutput {
                content: html_to_untrusted_markdown(&body),
                is_error: false,
                taint: TaintLevel::LocalOnly,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_and_untrusted_wrapping() {
        assert!(is_host_allowed("http://127.0.0.1:8080/api", &[]));
        assert!(!is_host_allowed("https://example.com/", &[]));
        assert!(is_host_allowed(
            "https://example.com/",
            &["example.com".to_owned()]
        ));
        let md = html_to_untrusted_markdown("<h1>Hello</h1><p>World</p>");
        assert!(md.starts_with("<untrusted_web_content>"));
        assert!(md.contains("Hello World"));
    }
}
