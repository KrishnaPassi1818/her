use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Machine-readable error category matching `packages/shared/src/errors/index.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    ModelError,
    ToolValidationError,
    ToolExecError,
    PermissionDenied,
    PrivacyBlocked,
    BudgetExceeded,
    LoopDetected,
    ConfigError,
    IoError,
    Cancelled,
}

/// Core error taxonomy for `fam` crates.
#[derive(Debug, Error, Serialize, Deserialize, JsonSchema)]
#[error("{user_message}")]
pub struct AanyaError {
    pub code: ErrorCode,
    pub retryable: bool,
    pub user_message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AanyaError {
    pub fn new(code: ErrorCode, user_message: impl Into<String>) -> Self {
        let retryable = matches!(code, ErrorCode::ModelError | ErrorCode::IoError);
        Self {
            code,
            retryable,
            user_message: user_message.into(),
            detail: None,
        }
    }

    #[must_use]
    pub fn with_retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}
