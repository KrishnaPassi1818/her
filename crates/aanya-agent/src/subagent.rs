//! Subagent role scoping, depth limits, and tool filtering (`R-P6-03`).

use aanya_types::{Tier, ToolSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentType {
    Explore,
    Plan,
    Code,
    Test,
    Browser,
}

pub const MAX_SUBAGENT_DEPTH: usize = 2;

/// Filters tools for a subagent (`Explore` and `Plan` receive read-only tools only).
pub fn filter_tools_for_subagent(kind: SubagentType, tools: &[ToolSpec]) -> Vec<ToolSpec> {
    match kind {
        SubagentType::Explore | SubagentType::Plan => tools
            .iter()
            .filter(|t| t.tier == Tier::ReadOnly && t.annotations.read_only_hint != Some(false))
            .cloned()
            .collect(),
        SubagentType::Code | SubagentType::Test | SubagentType::Browser => tools.to_vec(),
    }
}

/// Validates subagent recursion depth.
pub fn check_subagent_depth(depth: usize) -> Result<(), String> {
    if depth >= MAX_SUBAGENT_DEPTH {
        Err(format!(
            "subagent depth limit ({MAX_SUBAGENT_DEPTH}) exceeded"
        ))
    } else {
        Ok(())
    }
}
