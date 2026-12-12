//! Explicit agent execution state machine (`R-P6-01`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Idle,
    Thinking,
    ToolCall,
    AwaitingApproval,
    ToolExec,
    Verify,
    Done,
    Failed,
}

#[derive(Debug, Default)]
pub struct AgentStateMachine {
    state: Option<AgentState>,
}

impl AgentStateMachine {
    pub fn new() -> Self {
        Self {
            state: Some(AgentState::Idle),
        }
    }

    pub fn current(&self) -> AgentState {
        self.state.unwrap_or(AgentState::Idle)
    }

    /// Transitions to `next` if valid; returns `Err` on illegal state jumps.
    pub fn transition(&mut self, next: AgentState) -> Result<AgentState, String> {
        let cur = self.current();
        let valid = matches!(
            (cur, next),
            (AgentState::Idle, AgentState::Thinking)
                | (
                    AgentState::Thinking,
                    AgentState::ToolCall | AgentState::Done | AgentState::Failed
                )
                | (
                    AgentState::ToolCall,
                    AgentState::AwaitingApproval | AgentState::ToolExec | AgentState::Failed
                )
                | (
                    AgentState::AwaitingApproval,
                    AgentState::ToolExec | AgentState::Thinking | AgentState::Failed
                )
                | (
                    AgentState::ToolExec,
                    AgentState::Verify | AgentState::Thinking | AgentState::Failed
                )
                | (
                    AgentState::Verify,
                    AgentState::Thinking | AgentState::Done | AgentState::Failed
                )
        );
        if !valid {
            return Err(format!("invalid state transition: {cur:?} -> {next:?}"));
        }
        self.state = Some(next);
        Ok(next)
    }
}
