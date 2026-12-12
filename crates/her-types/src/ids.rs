use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! string_newtype {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }
    };
}

string_newtype!(SessionId, "Unique identifier for a fam session.");
string_newtype!(RunId, "Unique identifier for a single agent run.");
string_newtype!(ToolCallId, "Unique identifier for a tool call invocation.");
string_newtype!(BlobId, "Handle for an offloaded large output blob.");

/// Token count newtype for context budgeting.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct TokenCount(pub u64);

impl TokenCount {
    pub const fn new(count: u64) -> Self {
        Self(count)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Permission tier (0 = read-only .. 4 = destructive/admin).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(try_from = "u8", into = "u8")]
pub enum Tier {
    #[default]
    ReadOnly = 0,
    WorkspaceWrite = 1,
    PromptWrite = 2,
    ShellControl = 3,
    DestructiveAdmin = 4,
}

impl From<Tier> for u8 {
    fn from(value: Tier) -> Self {
        value as u8
    }
}

impl TryFrom<u8> for Tier {
    type Error = &'static str;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::ReadOnly),
            1 => Ok(Self::WorkspaceWrite),
            2 => Ok(Self::PromptWrite),
            3 => Ok(Self::ShellControl),
            4 => Ok(Self::DestructiveAdmin),
            _ => Err("tool tier must be in 0..=4"),
        }
    }
}
