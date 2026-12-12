//! `aanya-agent`: explicit state-machine loop, `Session` API, prompt assembly, handoff, and fix-loop (`R-P6-01`..`R-P6-06`).

pub mod fix_loop;
pub mod hooks;
pub mod state;
pub mod stuck;
pub mod subagent;

use aanya_context::{
    ContextConfig, ContextManager, HandoffPacket, build_deterministic_snapshot,
    should_trigger_handoff,
};
use aanya_policy::{PermissionGate, PolicyOptions};
use aanya_provider::{ChatChunk, ChatRequest, Provider};
use aanya_session::{CheckpointManager, SessionError};
use aanya_tools::{ToolRegistry, execute_tool_call};
use aanya_types::{AanyaError, AgentEvent, ErrorCode, Message, SessionCommand, ToolCall};
use futures::StreamExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub use fix_loop::{
    FixLoopController, StuckStrategy, build_failure_digest, is_protected_test_path,
};
pub use hooks::{HookEvent, HookManager, expand_slash_command, load_project_instructions};
pub use state::{AgentState, AgentStateMachine};
pub use stuck::{SamplingProfile, StuckDetector, sampling_profile_for_role};
pub use subagent::{
    MAX_SUBAGENT_DEPTH, SubagentType, check_subagent_depth, filter_tools_for_subagent,
};

/// Pure prompt assembly preserving a byte-identical stable prefix across turns.
pub fn assemble_system_prompt(
    core: &str,
    role_prompt: &str,
    project_instructions: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    if !core.trim().is_empty() {
        parts.push(core.trim().to_owned());
    }
    if !role_prompt.trim().is_empty() {
        parts.push(role_prompt.trim().to_owned());
    }
    if let Some(proj) = project_instructions
        && !proj.trim().is_empty()
    {
        parts.push(proj.trim().to_owned());
    }
    parts.join("\n\n")
}

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub model: String,
    pub role: String,
    pub max_steps: usize,
    pub max_ctx: u32,
    pub repetition_threshold: usize,
    pub workspace_root: Option<PathBuf>,
    pub checkpoint_dir: Option<PathBuf>,
    pub shared_checkpoints: Option<Arc<Mutex<CheckpointManager>>>,
    pub system_prompt: Option<String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            model: "qwen3.5:4b".to_owned(),
            role: "assistant".to_owned(),
            max_steps: 30,
            max_ctx: 8192,
            repetition_threshold: 3,
            workspace_root: None,
            checkpoint_dir: None,
            shared_checkpoints: None,
            system_prompt: None,
        }
    }
}

pub struct AgentLoop {
    provider: Arc<dyn Provider>,
    registry: Arc<ToolRegistry>,
    gate: Arc<PermissionGate>,
    context: ContextManager,
    checkpoints: Arc<Mutex<CheckpointManager>>,
    turn_counter: u64,
    cfg: AgentConfig,
    pub generation: u32,
}

impl AgentLoop {
    pub fn new(
        provider: Arc<dyn Provider>,
        registry: Arc<ToolRegistry>,
        gate: Arc<PermissionGate>,
        cfg: AgentConfig,
    ) -> Self {
        let context = ContextManager::new(ContextConfig {
            max_ctx: cfg.max_ctx,
            reserve_tokens: 1024,
            stub_tool_threshold_chars: 1200,
        });
        let checkpoints = if let Some(shared) = &cfg.shared_checkpoints {
            Arc::clone(shared)
        } else {
            let mgr = cfg
                .checkpoint_dir
                .as_deref()
                .and_then(|dir| CheckpointManager::open(dir).ok())
                .unwrap_or_default();
            Arc::new(Mutex::new(mgr))
        };
        Self {
            provider,
            registry,
            gate,
            context,
            checkpoints,
            turn_counter: 0,
            cfg,
            generation: 1,
        }
    }

    pub fn rewind_last_turn(&mut self) -> Result<Vec<PathBuf>, SessionError> {
        let mut guard = self
            .checkpoints
            .lock()
            .map_err(|_| std::io::Error::other("checkpoint lock poisoned"))?;
        guard.rewind_last()
    }

    fn resolve_checkpoint_path(&self, raw: &str) -> PathBuf {
        let p = PathBuf::from(raw);
        if p.is_absolute() {
            p
        } else if let Some(ws) = &self.cfg.workspace_root {
            ws.join(p)
        } else {
            p
        }
    }

    fn snapshot_before_tool(&mut self, tc: &ToolCall) {
        let clean = tc
            .name
            .strip_prefix("fs_")
            .or_else(|| tc.name.strip_prefix("fs."))
            .unwrap_or(&tc.name);
        let is_mutating_fs = matches!(
            clean,
            "write_file"
                | "create_file"
                | "append_file"
                | "replace_file"
                | "apply_edit"
                | "apply_patch"
                | "write_binary"
                | "edit_file"
                | "move_file"
                | "move"
                | "rename"
                | "copy"
                | "delete_file"
                | "delete"
                | "trash"
                | "remove_file"
                | "remove_dir"
                | "batch_operations"
        );
        if !is_mutating_fs {
            return;
        }
        let mut paths = Vec::new();
        for key in ["path", "source", "from", "destination", "to"] {
            if let Some(s) = tc.args.get(key).and_then(|v| v.as_str()) {
                paths.push(self.resolve_checkpoint_path(s));
            }
        }
        if clean == "rename"
            && let (Some(src), Some(new_name)) = (
                tc.args
                    .get("path")
                    .or_else(|| tc.args.get("source"))
                    .and_then(|v| v.as_str()),
                tc.args.get("new_name").and_then(|v| v.as_str()),
            )
        {
            let src_path = self.resolve_checkpoint_path(src);
            if let Some(parent) = src_path.parent() {
                paths.push(parent.join(new_name));
            }
        }
        if clean == "batch_operations"
            && let Some(ops) = tc.args.get("operations").and_then(|v| v.as_array())
        {
            for op in ops {
                for key in ["path", "source", "destination"] {
                    if let Some(s) = op.get(key).and_then(|v| v.as_str()) {
                        paths.push(self.resolve_checkpoint_path(s));
                    }
                }
            }
        }
        if let Ok(mut guard) = self.checkpoints.lock() {
            for p in paths {
                let _ = guard.snapshot_before_write(&p);
            }
        }
    }

    fn select_tools_for_turn(&self, history: &[Message]) -> Vec<aanya_types::ToolSpec> {
        const CORE_ALIASES: &[&str] = &[
            "fs_read_file",
            "fs_write_file",
            "fs_edit_file",
            "shell_run_command",
            "search_grep",
        ];
        const WEB_ALIASES: &[&str] = &[
            "fs_read_file",
            "fs_write_file",
            "browser_do",
            "browser_read",
            "browser_see",
            "browser_find",
            "browser_tab",
            "browser_upload",
        ];
        let all_specs = self.registry.specs();
        if all_specs.len() <= 12 {
            return all_specs;
        }
        let query = history
            .iter()
            .rev()
            .find_map(|m| match m {
                Message::User { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let ql = query.to_lowercase();
        let active_core = if ql.contains("http://")
            || ql.contains("https://")
            || ql.contains("browser")
            || ql.contains("website")
            || ql.contains("webpage")
            || ql.contains("login")
            || ql.contains("form")
        {
            WEB_ALIASES
        } else {
            CORE_ALIASES
        };
        self.registry.retrieve(query, active_core, 12)
    }

    /// Runs one user turn through the explicit state machine, emitting `AgentEvent`s.
    pub async fn run_turn(
        &mut self,
        history: &mut Vec<Message>,
        system_prompt: &str,
        tx: &mpsc::Sender<AgentEvent>,
        cancel: CancellationToken,
    ) -> Result<Option<HandoffPacket>, AanyaError> {
        let mut sm = AgentStateMachine::new();
        let mut stuck = StuckDetector::new(self.cfg.repetition_threshold);
        let mut total_tokens = 0_u64;
        let profile = sampling_profile_for_role(&self.cfg.role);
        self.turn_counter += 1;
        if let Ok(mut guard) = self.checkpoints.lock() {
            guard.begin_turn(self.turn_counter);
        }

        let _ = sm.transition(AgentState::Thinking);

        for step in 0..self.cfg.max_steps {
            if cancel.is_cancelled() {
                let _ = sm.transition(AgentState::Failed);
                let _ = tx
                    .send(AgentEvent::Error {
                        message: "Cancelled".to_owned(),
                    })
                    .await;
                return Err(AanyaError::new(
                    ErrorCode::Cancelled,
                    "Agent loop cancelled",
                ));
            }

            let tools = self.select_tools_for_turn(history);
            let prepared = self.context.prepare_context(system_prompt, &tools, history);

            if should_trigger_handoff(
                u32::try_from(prepared.estimated_tokens).unwrap_or(u32::MAX),
                self.cfg.max_ctx,
            ) {
                let goal = history
                    .iter()
                    .find_map(|m| match m {
                        Message::User { content, .. } => Some(content.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let pkt = build_deterministic_snapshot(history, goal, self.generation);
                self.generation += 1;
                return Ok(Some(pkt));
            }

            let req = ChatRequest {
                model: self.cfg.model.clone(),
                messages: prepared.messages,
                tools,
                num_ctx: Some(self.cfg.max_ctx),
                temperature: Some(profile.temperature),
                ..Default::default()
            };

            let (full_text, tool_calls, turn_tokens) =
                Self::collect_stream_response(self.provider.as_ref(), req, tx, &cancel).await?;
            total_tokens += turn_tokens;

            if tool_calls.is_empty() {
                history.push(Message::Assistant {
                    content: full_text.clone(),
                    tool_calls: None,
                });
                let _ = sm.transition(AgentState::Done);
                let _ = tx
                    .send(AgentEvent::Finish {
                        response: full_text,
                        total_tokens,
                    })
                    .await;
                return Ok(None);
            }

            let _ = sm.transition(AgentState::ToolCall);
            history.push(Message::Assistant {
                content: full_text,
                tool_calls: Some(tool_calls.clone()),
            });

            let _ = sm.transition(AgentState::ToolExec);
            self.execute_tool_batch(tool_calls, step, history, &mut stuck, &mut sm, tx, &cancel)
                .await?;

            let _ = sm.transition(AgentState::Verify);
            let _ = sm.transition(AgentState::Thinking);
        }

        let _ = sm.transition(AgentState::Failed);
        Err(AanyaError::new(
            ErrorCode::BudgetExceeded,
            format!("maxSteps ({}) exceeded", self.cfg.max_steps),
        ))
    }

    async fn collect_stream_response(
        provider: &dyn Provider,
        req: ChatRequest,
        tx: &mpsc::Sender<AgentEvent>,
        cancel: &CancellationToken,
    ) -> Result<(String, Vec<ToolCall>, u64), AanyaError> {
        let mut stream = provider
            .chat_stream(req, cancel.clone())
            .await
            .map_err(|e| AanyaError::new(ErrorCode::ModelError, e.message))?;

        let mut full_text = String::new();
        let mut tool_calls = Vec::new();
        let mut tokens = 0_u64;
        while let Some(item) = stream.next().await {
            let chunk: ChatChunk =
                item.map_err(|e| AanyaError::new(ErrorCode::ModelError, e.message))?;
            if !chunk.delta.is_empty() {
                full_text.push_str(&chunk.delta);
                let _ = tx
                    .send(AgentEvent::Chunk {
                        delta: chunk.delta,
                        tokens_per_sec: None,
                    })
                    .await;
            }
            if !chunk.tool_calls.is_empty() {
                tool_calls.extend(chunk.tool_calls);
            }
            if let Some(u) = chunk.usage {
                tokens += u.prompt_tokens + u.completion_tokens;
            }
        }
        Ok((full_text, tool_calls, tokens))
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_tool_batch(
        &mut self,
        tool_calls: Vec<ToolCall>,
        step: usize,
        history: &mut Vec<Message>,
        stuck: &mut StuckDetector,
        sm: &mut AgentStateMachine,
        tx: &mpsc::Sender<AgentEvent>,
        cancel: &CancellationToken,
    ) -> Result<(), AanyaError> {
        for tc in tool_calls {
            if cancel.is_cancelled() {
                let _ = sm.transition(AgentState::Failed);
                return Err(AanyaError::new(
                    ErrorCode::Cancelled,
                    "Agent loop cancelled before tool execution",
                ));
            }
            let sig = format!(
                "{}:{}",
                tc.name,
                serde_json::to_string(&tc.args).unwrap_or_default()
            );
            if stuck.record_call(sig) {
                let _ = sm.transition(AgentState::Failed);
                return Err(AanyaError::new(
                    ErrorCode::LoopDetected,
                    format!("Repeated identical tool call '{}' at step {step}", tc.name),
                ));
            }
            let _ = tx
                .send(AgentEvent::ToolCall {
                    id: tc.id.clone(),
                    name: tc.name.clone(),
                    args: tc.args.clone(),
                })
                .await;

            let started = std::time::Instant::now();
            self.snapshot_before_tool(&tc);
            let res =
                execute_tool_call(&self.registry, &self.gate, None, &tc, cancel.clone()).await;
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let _ = stuck.record_result(res.is_error == Some(true));
            let _ = tx
                .send(AgentEvent::ToolResult {
                    call_id: res.call_id.clone(),
                    is_error: res.is_error == Some(true),
                    content: res.content.clone(),
                    duration_ms: Some(elapsed_ms),
                })
                .await;
            history.push(Message::Tool {
                call_id: res.call_id,
                name: res.name,
                content: res.content,
                is_error: res.is_error,
            });
        }
        Ok(())
    }
}

/// Frontends interact with `aanya-agent` exclusively via `Session` (`send` / `events`).
pub struct Session {
    cmd_tx: mpsc::Sender<SessionCommand>,
    event_rx: mpsc::Receiver<AgentEvent>,
}

impl Session {
    pub fn spawn(
        provider: Arc<dyn Provider>,
        registry: Arc<ToolRegistry>,
        cfg: AgentConfig,
    ) -> Self {
        Self::spawn_with_policy(provider, registry, cfg, &PolicyOptions::default(), None)
    }

    pub fn spawn_with_policy(
        provider: Arc<dyn Provider>,
        registry: Arc<ToolRegistry>,
        cfg: AgentConfig,
        policy: &PolicyOptions,
        pause_reason: Option<String>,
    ) -> Self {
        let (cmd_tx, mut cmd_rx) = mpsc::channel::<SessionCommand>(32);
        let (event_tx, event_rx) = mpsc::channel::<AgentEvent>(128);
        let mut gate_inner = PermissionGate::new(policy);
        if let Some(reason) = pause_reason {
            gate_inner.set_pause_all(true, Some(reason));
        }
        let gate = Arc::new(gate_inner);

        tokio::spawn(async move {
            let mut agent = AgentLoop::new(provider, registry, gate, cfg.clone());
            let mut history = Vec::new();
            let cancel = CancellationToken::new();

            let _ = event_tx
                .send(AgentEvent::Init {
                    model: cfg.model,
                    max_ctx: cfg.max_ctx,
                    tier: "default".to_owned(),
                    is_local: true,
                    cwd: ".".to_owned(),
                    role: cfg.role,
                })
                .await;

            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    SessionCommand::UserInput { text } => {
                        let trimmed = text.trim();
                        if trimmed == "/undo" || trimmed == "/rewind" {
                            match agent.rewind_last_turn() {
                                Ok(paths) => {
                                    let joined = paths
                                        .iter()
                                        .map(|p| p.display().to_string())
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    let _ = event_tx
                                        .send(AgentEvent::Finish {
                                            response: format!("Rewound: {joined}"),
                                            total_tokens: 0,
                                        })
                                        .await;
                                }
                                Err(err) => {
                                    let _ = event_tx
                                        .send(AgentEvent::Error {
                                            message: err.to_string(),
                                        })
                                        .await;
                                }
                            }
                            continue;
                        }
                        history.push(Message::User {
                            content: text,
                            parts: None,
                        });
                        let sys_prompt = agent.cfg.system_prompt.clone().unwrap_or_else(|| {
                            let profile = if agent.cfg.model.to_lowercase().contains("qwen") {
                                Some(include_str!("../../../prompts/profiles/qwen35.md"))
                            } else {
                                None
                            };
                            assemble_system_prompt(
                                include_str!("../../../prompts/core.md"),
                                include_str!("../../../prompts/roles/assistant.medium.md"),
                                profile,
                            )
                        });
                        if let Err(err) = agent
                            .run_turn(&mut history, &sys_prompt, &event_tx, cancel.clone())
                            .await
                        {
                            let _ = event_tx
                                .send(AgentEvent::Error {
                                    message: err.user_message,
                                })
                                .await;
                        }
                    }
                    SessionCommand::ApprovalDecision { .. } => {}
                    SessionCommand::Interrupt => {
                        cancel.cancel();
                    }
                    SessionCommand::Exit => {
                        let _ = event_tx.send(AgentEvent::Exit).await;
                        break;
                    }
                }
            }
        });

        Self { cmd_tx, event_rx }
    }

    pub async fn send(
        &self,
        cmd: SessionCommand,
    ) -> Result<(), mpsc::error::SendError<SessionCommand>> {
        self.cmd_tx.send(cmd).await
    }

    pub async fn next_event(&mut self) -> Option<AgentEvent> {
        self.event_rx.recv().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aanya_provider::ollama::{OllamaConfig, OllamaProvider};
    use aanya_testkit::{MockOllamaServer, load_golden_transcript};
    use aanya_types::Tier;
    use std::path::PathBuf;

    #[test]
    fn state_machine_and_subagent_and_fix_loop_invariants() {
        let mut sm = AgentStateMachine::new();
        assert!(sm.transition(AgentState::Thinking).is_ok());
        assert!(sm.transition(AgentState::Done).is_ok());
        assert!(sm.transition(AgentState::ToolExec).is_err());

        assert!(check_subagent_depth(0).is_ok());
        assert!(check_subagent_depth(2).is_err());

        let mut fl = FixLoopController::new(6);
        assert_eq!(fl.next_strategy(true), StuckStrategy::DiagnoseAndEdit);
        assert_eq!(fl.next_strategy(true), StuckStrategy::RereadDiff);
        assert_eq!(fl.next_strategy(true), StuckStrategy::RevertCheckpoint);

        assert!(is_protected_test_path(
            "tests/oracle/golden/01.jsonl",
            &["tests/**".to_owned()]
        ));
        assert!(!is_protected_test_path(
            "src/lib.rs",
            &["tests/**".to_owned()]
        ));

        // Verify oracle golden transcript 01 is readable from aanya-agent tests
        let g01 = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/oracle/golden/01-simple-text-response.jsonl");
        assert!(load_golden_transcript(&g01).is_ok());
        let _ = Tier::ReadOnly;
    }

    #[tokio::test]
    async fn session_streams_events_from_mock_ollama() {
        let Ok(srv) = MockOllamaServer::start("Hello from Rust Session!").await else {
            return;
        };
        let Ok(provider) = OllamaProvider::new(OllamaConfig {
            base_url: srv.base_url(),
            ..Default::default()
        }) else {
            return;
        };
        let mut session = Session::spawn(
            Arc::new(provider),
            Arc::new(ToolRegistry::new()),
            AgentConfig::default(),
        );
        let first = session.next_event().await;
        assert!(matches!(first, Some(AgentEvent::Init { .. })));

        assert!(
            session
                .send(SessionCommand::UserInput {
                    text: "hi".to_owned()
                })
                .await
                .is_ok()
        );
        let mut got_finish = false;
        while let Some(ev) = session.next_event().await {
            if let AgentEvent::Finish { response, .. } = ev {
                assert_eq!(response, "Hello from Rust Session!");
                got_finish = true;
                break;
            }
        }
        assert!(got_finish);
        let _ = session.send(SessionCommand::Exit).await;
    }

    #[tokio::test]
    async fn ax7_session_wires_system_prompt_low_temp_and_web_retrieval() {
        use aanya_provider::scripted::{ScriptedProvider, ScriptedTurn};
        assert!(sampling_profile_for_role("assistant").temperature <= 0.2);

        let provider = Arc::new(ScriptedProvider::new(vec![ScriptedTurn::Text(
            "ok".to_owned(),
        )]));
        let mut session = Session::spawn(
            Arc::clone(&provider) as Arc<dyn Provider>,
            Arc::new(ToolRegistry::new()),
            AgentConfig::default(),
        );
        let _ = session.next_event().await;
        let _ = session
            .send(SessionCommand::UserInput {
                text: "Go to http://127.0.0.1:8080/".to_owned(),
            })
            .await;
        while let Some(ev) = session.next_event().await {
            if matches!(ev, AgentEvent::Finish { .. }) {
                break;
            }
        }
        assert!(provider.system_contains(0, "untrusted_web_content"));
        let _ = session.send(SessionCommand::Exit).await;
    }
}
