use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Supported model provider identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    Ollama,
    Gemini,
    Mistral,
}

/// Whether a provider runs locally or over a remote API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Local,
    Cloud,
}

/// Parsed canonical `provider:model` reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ModelRef {
    pub provider: ProviderId,
    pub model: String,
    pub raw: String,
}

impl ModelRef {
    /// Parses `provider:model`, defaulting bare names (e.g. `qwen3.5:4b`) to `ollama`.
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("model reference cannot be empty");
        }
        if let Some((prefix, rest)) = trimmed.split_once(':') {
            let provider = match prefix {
                "ollama" => Some(ProviderId::Ollama),
                "gemini" => Some(ProviderId::Gemini),
                "mistral" => Some(ProviderId::Mistral),
                _ => None,
            };
            if let Some(p) = provider {
                if rest.is_empty() {
                    return Err("model name after provider prefix cannot be empty");
                }
                return Ok(Self {
                    provider: p,
                    model: rest.to_owned(),
                    raw: trimmed.to_owned(),
                });
            }
        }
        Ok(Self {
            provider: ProviderId::Ollama,
            model: trimmed.to_owned(),
            raw: trimmed.to_owned(),
        })
    }
}

/// Placement of a model on local/remote compute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModelPlacement {
    Gpu,
    Cpu,
    Remote,
}

/// Capabilities reported or configured for a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct ModelCapabilities {
    pub context_window: u32,
    #[serde(default = "default_max_output")]
    pub max_output: u32,
    #[serde(default = "default_true")]
    pub tools: bool,
    #[serde(default)]
    pub parallel_tools: bool,
    #[serde(default = "default_true")]
    pub json_schema: bool,
    #[serde(default = "default_true")]
    pub streaming: bool,
    #[serde(default)]
    pub vision: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement: Option<ModelPlacement>,
}

const fn default_max_output() -> u32 {
    4096
}

const fn default_true() -> bool {
    true
}

/// Provider error classification matching `ProviderErrorCodeSchema`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProviderErrorCode {
    Auth,
    RateLimit,
    Quota,
    ContextLength,
    Server,
    Network,
    Timeout,
    BadRequest,
    Unknown,
}
