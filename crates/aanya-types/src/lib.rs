//! Core domain types, IDs, events, commands, tool specs, and JSON schemas for `fam`.

pub mod errors;
pub mod events;
pub mod ids;
pub mod message;
pub mod provider;
pub mod tool;

pub use errors::{AanyaError, ErrorCode};
pub use events::{AgentEvent, SessionCommand};
pub use ids::{BlobId, RunId, SessionId, Tier, TokenCount, ToolCallId};
pub use message::{Message, Part, TaintLevel, ToolCall, ToolResult};
pub use provider::{
    ModelCapabilities, ModelPlacement, ModelRef, ProviderErrorCode, ProviderId, ProviderKind,
};
pub use tool::{NormalizedToolResult, ToolAnnotations, ToolExecutionStatus, ToolSpec};

use schemars::schema_for;

/// Returns `(schema_filename, json_schema)` pairs for all frozen contract types.
pub fn all_schemas() -> Vec<(&'static str, serde_json::Value)> {
    vec![
        (
            "message.schema.json",
            serde_json::to_value(schema_for!(Message)).unwrap_or_default(),
        ),
        (
            "tool-spec.schema.json",
            serde_json::to_value(schema_for!(ToolSpec)).unwrap_or_default(),
        ),
        (
            "tool-result.schema.json",
            serde_json::to_value(schema_for!(ToolResult)).unwrap_or_default(),
        ),
        (
            "normalized-tool-result.schema.json",
            serde_json::to_value(schema_for!(NormalizedToolResult)).unwrap_or_default(),
        ),
        (
            "model-ref.schema.json",
            serde_json::to_value(schema_for!(ModelRef)).unwrap_or_default(),
        ),
        (
            "agent-event.schema.json",
            serde_json::to_value(schema_for!(AgentEvent)).unwrap_or_default(),
        ),
        (
            "session-command.schema.json",
            serde_json::to_value(schema_for!(SessionCommand)).unwrap_or_default(),
        ),
        (
            "aanya-error.schema.json",
            serde_json::to_value(schema_for!(AanyaError)).unwrap_or_default(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_ref_defaults_bare_names_to_ollama() {
        let m = ModelRef::parse("qwen3.5:4b");
        assert_eq!(
            m,
            Ok(ModelRef {
                provider: ProviderId::Ollama,
                model: "qwen3.5:4b".to_owned(),
                raw: "qwen3.5:4b".to_owned(),
            })
        );
    }

    #[test]
    fn model_ref_parses_explicit_provider() {
        let m = ModelRef::parse("mistral:codestral-latest");
        assert_eq!(
            m,
            Ok(ModelRef {
                provider: ProviderId::Mistral,
                model: "codestral-latest".to_owned(),
                raw: "mistral:codestral-latest".to_owned(),
            })
        );
    }

    #[test]
    fn tier_bounds_enforced() {
        assert_eq!(Tier::try_from(0), Ok(Tier::ReadOnly));
        assert_eq!(Tier::try_from(4), Ok(Tier::DestructiveAdmin));
        assert!(Tier::try_from(5).is_err());
    }

    #[test]
    fn schemas_are_non_empty() {
        let schemas = all_schemas();
        assert_eq!(schemas.len(), 8);
        for (name, val) in schemas {
            assert!(val.is_object(), "{name} should serialize to a JSON object");
        }
    }
}
