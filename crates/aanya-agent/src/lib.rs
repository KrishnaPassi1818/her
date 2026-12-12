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
use aanya_tools::{ApprovalReply, ToolRegistry, execute_tool_call_with_approval};
use aanya_types::{AanyaError, AgentEvent, ErrorCode, Message, SessionCommand, ToolCall};
use futures::StreamExt;
use std::collections::BTreeSet;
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
    /// When `true`, promptable policy checks (`requires_prompt`) emit `AgentEvent::ApprovalRequest`
    /// and await `SessionCommand::ApprovalDecision` instead of failing immediately.
    pub interactive_approval: bool,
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
            interactive_approval: false,
        }
    }
}

/// Interactive approval response forwarded from `SessionCommand::ApprovalDecision`.
#[derive(Debug, Clone)]
pub struct PendingApprovalReply {
    pub request_id: String,
    pub decision: String,
}

pub struct AgentLoop {
    provider: Arc<dyn Provider>,
    registry: Arc<ToolRegistry>,
    gate: Arc<PermissionGate>,
    session_grants: BTreeSet<String>,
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
            session_grants: BTreeSet::new(),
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
        let all_specs = self.registry.specs();
        if all_specs.len() <= 16 {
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
        let (active, cap) = active_tool_aliases_for_query(query);
        self.registry.retrieve(query, &active, cap)
    }

    /// Runs one user turn through the explicit state machine, emitting `AgentEvent`s.
    pub async fn run_turn(
        &mut self,
        history: &mut Vec<Message>,
        system_prompt: &str,
        tx: &mpsc::Sender<AgentEvent>,
        cancel: CancellationToken,
    ) -> Result<Option<HandoffPacket>, AanyaError> {
        self.run_turn_with_approvals(history, system_prompt, tx, None, cancel)
            .await
    }

    /// Runs one user turn, optionally reading interactive approval replies from `approval_rx`.
    pub async fn run_turn_with_approvals(
        &mut self,
        history: &mut Vec<Message>,
        system_prompt: &str,
        tx: &mpsc::Sender<AgentEvent>,
        mut approval_rx: Option<&mut mpsc::Receiver<PendingApprovalReply>>,
        cancel: CancellationToken,
    ) -> Result<Option<HandoffPacket>, AanyaError> {
        let mut sm = AgentStateMachine::new();
        let mut stuck = StuckDetector::new(self.cfg.repetition_threshold);
        let mut loop_warnings = 0_usize;
        let mut total_tokens = 0_u64;
        let profile = sampling_profile_for_role(&self.cfg.role);
        self.turn_counter += 1;
        if let Ok(mut guard) = self.checkpoints.lock() {
            guard.begin_turn(self.turn_counter);
        }

        let _ = sm.transition(AgentState::Thinking);

        let mut retried_parse = false;
        let mut nudged_empty = false;

        for step in 0..self.cfg.max_steps {
            if cancel.is_cancelled() {
                let _ = sm.transition(AgentState::Failed);
                return Err(AanyaError::new(
                    ErrorCode::Cancelled,
                    "Agent loop cancelled",
                ));
            }

            let tools = self.select_tools_for_turn(history);
            let prepared = self.context.prepare_context(system_prompt, &tools, history);
            if let Some(pkt) = self.maybe_handoff(prepared.estimated_tokens, history) {
                return Ok(Some(pkt));
            }

            let Some((full_text, tool_calls, turn_tokens)) = self
                .stream_step_with_parse_recovery(
                    prepared.messages,
                    tools,
                    profile.temperature,
                    tx,
                    &cancel,
                    &mut retried_parse,
                    history,
                )
                .await?
            else {
                continue;
            };
            total_tokens += turn_tokens;

            if tool_calls.is_empty() {
                if full_text.trim().is_empty() && step > 0 && !nudged_empty {
                    nudged_empty = true;
                    history.push(Message::User {
                        content: "Provide a concise final plain-text summary of your verified results, filenames, exit codes, and answers.".to_owned(),
                        parts: None,
                    });
                    continue;
                }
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
            self.execute_tool_batch(
                tool_calls,
                step,
                history,
                &mut stuck,
                &mut loop_warnings,
                &mut sm,
                tx,
                approval_rx.as_deref_mut(),
                &cancel,
            )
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

    fn maybe_handoff(
        &mut self,
        estimated_tokens: u64,
        history: &[Message],
    ) -> Option<HandoffPacket> {
        if !should_trigger_handoff(
            u32::try_from(estimated_tokens).unwrap_or(u32::MAX),
            self.cfg.max_ctx,
        ) {
            return None;
        }
        let goal = history
            .iter()
            .find_map(|m| match m {
                Message::User { content, .. } => Some(content.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let pkt = build_deterministic_snapshot(history, goal, self.generation);
        self.generation += 1;
        Some(pkt)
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
    async fn stream_step_with_parse_recovery(
        &self,
        messages: Vec<Message>,
        tools: Vec<aanya_types::ToolSpec>,
        temperature: f64,
        tx: &mpsc::Sender<AgentEvent>,
        cancel: &CancellationToken,
        retried_parse: &mut bool,
        history: &mut Vec<Message>,
    ) -> Result<Option<(String, Vec<ToolCall>, u64)>, AanyaError> {
        let req = ChatRequest {
            model: self.cfg.model.clone(),
            messages,
            tools,
            num_ctx: Some(self.cfg.max_ctx),
            temperature: Some(temperature),
            think: if self.cfg.model.to_lowercase().contains("qwen") {
                Some(false)
            } else {
                None
            },
            ..Default::default()
        };
        match Self::collect_stream_response(self.provider.as_ref(), req, tx, cancel).await {
            Ok(v) => Ok(Some(v)),
            Err(e)
                if !*retried_parse
                    && (e.user_message.contains("XML")
                        || e.user_message.contains("json")
                        || e.user_message.contains("parse")) =>
            {
                *retried_parse = true;
                history.push(Message::User {
                    content: "Your previous response had a malformed tool-call syntax. Retry using valid function tool call arguments or reply in plain text.".to_owned(),
                    parts: None,
                });
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_tool_batch(
        &mut self,
        tool_calls: Vec<ToolCall>,
        step: usize,
        history: &mut Vec<Message>,
        stuck: &mut StuckDetector,
        loop_warnings: &mut usize,
        sm: &mut AgentStateMachine,
        tx: &mpsc::Sender<AgentEvent>,
        mut approval_rx: Option<&mut mpsc::Receiver<PendingApprovalReply>>,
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
            if !self
                .check_loop_guard(&tc, step, history, stuck, loop_warnings, sm, tx)
                .await?
            {
                continue;
            }
            self.run_single_tool_call(&tc, history, stuck, tx, approval_rx.as_deref_mut(), cancel)
                .await;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn check_loop_guard(
        &self,
        tc: &ToolCall,
        step: usize,
        history: &mut Vec<Message>,
        stuck: &mut StuckDetector,
        loop_warnings: &mut usize,
        sm: &mut AgentStateMachine,
        tx: &mpsc::Sender<AgentEvent>,
    ) -> Result<bool, AanyaError> {
        let sig = format!(
            "{}:{}",
            tc.name,
            serde_json::to_string(&tc.args).unwrap_or_default()
        );
        if !stuck.record_call(sig) {
            return Ok(true);
        }
        *loop_warnings += 1;
        if *loop_warnings >= 3 {
            let _ = sm.transition(AgentState::Failed);
            return Err(AanyaError::new(
                ErrorCode::LoopDetected,
                format!("Repeated identical tool call '{}' at step {step}", tc.name),
            ));
        }
        let warn_msg = format!(
            "Loop guard: repeated call to '{}' blocked. Switch to a different tool or write your final verified result.",
            tc.name
        );
        let _ = tx
            .send(AgentEvent::Warning {
                message: warn_msg.clone(),
            })
            .await;
        history.push(Message::Tool {
            call_id: tc.id.clone(),
            name: tc.name.clone(),
            content: warn_msg,
            is_error: Some(true),
        });
        Ok(false)
    }

    async fn run_single_tool_call(
        &mut self,
        tc: &ToolCall,
        history: &mut Vec<Message>,
        stuck: &mut StuckDetector,
        tx: &mpsc::Sender<AgentEvent>,
        approval_rx: Option<&mut mpsc::Receiver<PendingApprovalReply>>,
        cancel: &CancellationToken,
    ) {
        let _ = tx
            .send(AgentEvent::ToolCall {
                id: tc.id.clone(),
                name: tc.name.clone(),
                args: tc.args.clone(),
            })
            .await;

        let started = std::time::Instant::now();
        self.snapshot_before_tool(tc);
        let interactive = self.cfg.interactive_approval;
        let tc_args = tc.args.clone();
        let granted_ref = &self.session_grants;
        let new_grant = Arc::new(Mutex::new(None::<String>));
        let new_grant_inner = Arc::clone(&new_grant);
        let tx_ev = tx.clone();
        let cancel_tok = cancel.clone();
        let res = execute_tool_call_with_approval(
            &self.registry,
            &self.gate,
            None,
            tc,
            cancel.clone(),
            move |info| {
                await_approval_reply(
                    info,
                    tc_args,
                    interactive,
                    granted_ref,
                    new_grant_inner,
                    approval_rx,
                    tx_ev,
                    cancel_tok,
                )
            },
        )
        .await;
        if let Ok(mut g) = new_grant.lock()
            && let Some(name) = g.take()
        {
            self.session_grants.insert(name);
        }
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
        let (cmd_tx, cmd_rx) = mpsc::channel::<SessionCommand>(32);
        let (turn_tx, turn_rx) = mpsc::channel::<Option<TurnRequest>>(32);
        let (approval_tx, approval_rx) = mpsc::channel::<PendingApprovalReply>(16);
        let (event_tx, event_rx) = mpsc::channel::<AgentEvent>(128);
        let mut gate_inner = PermissionGate::new(policy);
        if let Some(reason) = pause_reason {
            gate_inner.set_pause_all(true, Some(reason));
        }
        let gate = Arc::new(gate_inner);
        let session_cancel = CancellationToken::new();
        let router_cancel = session_cancel.clone();
        let active_turn_cancel = Arc::new(Mutex::new(None::<CancellationToken>));

        tokio::spawn(route_session_commands(
            cmd_rx,
            turn_tx,
            approval_tx,
            router_cancel,
            Arc::clone(&active_turn_cancel),
        ));
        tokio::spawn(run_session_actor(
            agent_deps(provider, registry, gate, cfg),
            turn_rx,
            approval_rx,
            event_tx,
            session_cancel,
            active_turn_cancel,
        ));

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

fn active_tool_aliases_for_query(query: &str) -> (Vec<&'static str>, usize) {
    const CORE_ALIASES: &[&str] = &[
        "fs_read_file",
        "fs_write_file",
        "fs_edit_file",
        "fs_create_directory",
        "fs_list_dir",
        "fs_glob",
        "fs_move_file",
        "fs_delete_file",
        "fs_undo",
        "shell_run_command",
        "search_grep",
        "git_exec",
        "code_test_run",
    ];
    const WEB_ALIASES: &[&str] = &[
        "browser_launch",
        "browser_tabs",
        "browser_navigate",
        "browser_search",
        "browser_click",
        "browser_type",
        "browser_extract",
        "browser_screenshot",
        "browser_download",
        "browser_detect",
    ];
    const EMAIL_ALIASES: &[&str] = &[
        "email_list",
        "email_get",
        "email_summarize",
        "email_create_draft",
        "email_send",
    ];
    const DESKTOP_ALIASES: &[&str] = &[
        "desktop_apps_list",
        "desktop_apps_search",
        "desktop_app_open",
        "desktop_windows_list",
        "desktop_wait_for",
        "desktop_list_processes",
        "desktop_kill_process",
        "desktop_screenshot",
    ];

    let ql = query.to_lowercase();
    let mut active: Vec<&'static str> = vec!["fs_read_file", "fs_write_file"];
    let want_web = ql.contains("http://")
        || ql.contains("https://")
        || ql.contains("browser")
        || ql.contains("website")
        || ql.contains("webpage")
        || ql.contains("login")
        || ql.contains("form")
        || ql.contains("guitar")
        || ql.contains("catalogue")
        || ql.contains("ecommerce")
        || ql.contains("tab");
    let want_email = ql.contains("email")
        || ql.contains("inbox")
        || ql.contains("mailbox")
        || ql.contains("draft")
        || ql.contains("reply");
    let want_desktop = ql.contains("calculator")
        || ql.contains("application")
        || ql.contains("app")
        || ql.contains("window")
        || ql.contains("desktop")
        || ql.contains("process");
    if want_web {
        active.extend_from_slice(WEB_ALIASES);
    }
    if want_email {
        active.extend_from_slice(EMAIL_ALIASES);
    }
    if want_desktop {
        active.extend_from_slice(DESKTOP_ALIASES);
    }
    if !want_web && !want_email && !want_desktop {
        active.extend_from_slice(CORE_ALIASES);
    } else {
        active.extend_from_slice(&["shell_run_command", "search_grep", "fs_list_dir"]);
    }
    let cap = if usize::from(want_web) + usize::from(want_email) + usize::from(want_desktop) > 1 {
        20
    } else {
        16
    };
    (active, cap)
}

#[allow(clippy::too_many_arguments)]
async fn await_approval_reply(
    info: aanya_tools::ApprovalRequestInfo,
    tc_args: std::collections::BTreeMap<String, serde_json::Value>,
    interactive: bool,
    granted_ref: &BTreeSet<String>,
    new_grant_inner: Arc<Mutex<Option<String>>>,
    rx_reborrow: Option<&mut mpsc::Receiver<PendingApprovalReply>>,
    tx_ev: mpsc::Sender<AgentEvent>,
    cancel_tok: CancellationToken,
) -> ApprovalReply {
    if granted_ref.contains(&info.tool_name) || granted_ref.contains("*") {
        return ApprovalReply::ApproveOnce;
    }
    if !interactive {
        return ApprovalReply::Deny(None);
    }
    let Some(rx) = rx_reborrow else {
        return ApprovalReply::Deny(None);
    };
    let _ = tx_ev
        .send(AgentEvent::ApprovalRequest {
            id: info.call_id.clone(),
            tool_name: info.tool_name.clone(),
            args: tc_args,
            tier: info.tier,
            reason: Some(info.reason),
        })
        .await;
    tokio::select! {
        () = cancel_tok.cancelled() => {
            ApprovalReply::Deny(Some("Cancelled awaiting approval".to_owned()))
        }
        maybe = tokio::time::timeout(std::time::Duration::from_secs(60), rx.recv()) => {
            match maybe {
                Ok(Some(rep)) if rep.request_id == info.call_id || rep.request_id.is_empty() => {
                    let d = rep.decision.to_ascii_lowercase();
                    if d == "allow_session" || d == "approve_session" || d == "always" {
                        if let Ok(mut g) = new_grant_inner.lock() {
                            *g = Some(info.tool_name.clone());
                        }
                        ApprovalReply::ApproveSession
                    } else if d == "allow_once"
                        || d == "approve"
                        || d == "approve_once"
                        || d == "yes"
                        || d == "allow"
                        || d == "edit_args"
                    {
                        ApprovalReply::ApproveOnce
                    } else {
                        ApprovalReply::Deny(Some("User denied approval".to_owned()))
                    }
                }
                Ok(Some(_)) => ApprovalReply::Deny(Some("Mismatched approval request id".to_owned())),
                Ok(None) | Err(_) => ApprovalReply::Deny(Some("Approval timed out or channel closed".to_owned())),
            }
        }
    }
}

struct SessionDeps {
    provider: Arc<dyn Provider>,
    registry: Arc<ToolRegistry>,
    gate: Arc<PermissionGate>,
    cfg: AgentConfig,
}

fn agent_deps(
    provider: Arc<dyn Provider>,
    registry: Arc<ToolRegistry>,
    gate: Arc<PermissionGate>,
    cfg: AgentConfig,
) -> SessionDeps {
    SessionDeps {
        provider,
        registry,
        gate,
        cfg,
    }
}

struct TurnRequest {
    text: String,
    cancel: CancellationToken,
}

async fn route_session_commands(
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
    turn_tx: mpsc::Sender<Option<TurnRequest>>,
    approval_tx: mpsc::Sender<PendingApprovalReply>,
    session_cancel: CancellationToken,
    active_turn_cancel: Arc<Mutex<Option<CancellationToken>>>,
) {
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            SessionCommand::UserInput { text } => {
                let turn_cancel = session_cancel.child_token();
                if let Ok(mut guard) = active_turn_cancel.lock() {
                    *guard = Some(turn_cancel.clone());
                }
                let _ = turn_tx
                    .send(Some(TurnRequest {
                        text,
                        cancel: turn_cancel,
                    }))
                    .await;
            }
            SessionCommand::ApprovalDecision {
                request_id,
                decision,
                ..
            } => {
                let _ = approval_tx
                    .send(PendingApprovalReply {
                        request_id,
                        decision,
                    })
                    .await;
            }
            SessionCommand::Interrupt => {
                if let Ok(guard) = active_turn_cancel.lock()
                    && let Some(tok) = guard.as_ref()
                {
                    tok.cancel();
                }
            }
            SessionCommand::Exit => {
                session_cancel.cancel();
                let _ = turn_tx.send(None).await;
                break;
            }
        }
    }
}

fn clear_active_turn_cancel(active_turn_cancel: &Arc<Mutex<Option<CancellationToken>>>) {
    if let Ok(mut guard) = active_turn_cancel.lock() {
        *guard = None;
    }
}

fn build_session_system_prompt(cfg: &AgentConfig) -> String {
    let mut sys_prompt = cfg.system_prompt.clone().unwrap_or_else(|| {
        let profile = if cfg.model.to_lowercase().contains("qwen") {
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
    if let Some(ws) = &cfg.workspace_root {
        let note = format!(
            "\n\n## Active Workspace\nWorkspace root (working directory): {}\nPass workspace-relative paths (e.g. 'README.md', 'src/lib.rs') or exact paths inside the workspace to file tools. Shell commands run directly inside the workspace root; do NOT prepend 'cd <workspace> &&'. Always prefer specialized file/search/browser/email tools before shell commands, and invoke ONLY tools defined in your tool schema.",
            ws.display()
        );
        sys_prompt.push_str(&note);
    }
    sys_prompt
}

async fn run_session_actor(
    deps: SessionDeps,
    mut turn_rx: mpsc::Receiver<Option<TurnRequest>>,
    mut approval_rx: mpsc::Receiver<PendingApprovalReply>,
    event_tx: mpsc::Sender<AgentEvent>,
    _session_cancel: CancellationToken,
    active_turn_cancel: Arc<Mutex<Option<CancellationToken>>>,
) {
    let cwd_display = deps
        .cfg
        .workspace_root
        .as_ref()
        .map_or_else(|| ".".to_owned(), |p| p.display().to_string());
    let mut agent = AgentLoop::new(deps.provider, deps.registry, deps.gate, deps.cfg.clone());
    let mut history = Vec::new();
    let _ = event_tx
        .send(AgentEvent::Init {
            model: deps.cfg.model,
            max_ctx: deps.cfg.max_ctx,
            tier: "default".to_owned(),
            is_local: true,
            cwd: cwd_display,
            role: deps.cfg.role,
        })
        .await;

    while let Some(maybe_req) = turn_rx.recv().await {
        let Some(TurnRequest { text, cancel }) = maybe_req else {
            let _ = event_tx.send(AgentEvent::Exit).await;
            break;
        };
        let trimmed = text.trim();
        if trimmed == "/clear" {
            history.clear();
            let _ = event_tx.send(AgentEvent::Clear).await;
            clear_active_turn_cancel(&active_turn_cancel);
            continue;
        }
        if trimmed == "/exit" || trimmed == "/quit" {
            let _ = event_tx.send(AgentEvent::Exit).await;
            break;
        }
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
            clear_active_turn_cancel(&active_turn_cancel);
            continue;
        }
        history.push(Message::User {
            content: text,
            parts: None,
        });
        let sys_prompt = build_session_system_prompt(&agent.cfg);
        if let Err(err) = agent
            .run_turn_with_approvals(
                &mut history,
                &sys_prompt,
                &event_tx,
                Some(&mut approval_rx),
                cancel,
            )
            .await
        {
            let _ = event_tx
                .send(AgentEvent::Error {
                    message: err.user_message,
                })
                .await;
        }
        clear_active_turn_cancel(&active_turn_cancel);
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

    fn build_dummy_tier3_registry() -> (Arc<std::sync::atomic::AtomicUsize>, ToolRegistry) {
        use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput};
        use aanya_types::{ToolAnnotations, ToolSpec};
        use futures::future::BoxFuture;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct DummyTier3Tool(Arc<AtomicUsize>, ToolSpec);
        impl Tool for DummyTier3Tool {
            fn spec(&self) -> &ToolSpec {
                &self.1
            }
            fn call(
                &self,
                _ctx: ToolCtx,
                _args: serde_json::Value,
            ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
                let hits = Arc::clone(&self.0);
                Box::pin(async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Ok(ToolOutput {
                        content: "sent_ok".to_owned(),
                        ..Default::default()
                    })
                })
            }
        }

        let hits = Arc::new(AtomicUsize::new(0));
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(DummyTier3Tool(
            Arc::clone(&hits),
            ToolSpec {
                name: "email.send".to_owned(),
                alias: "email_send".to_owned(),
                description: "Send test email".to_owned(),
                short_description: None,
                input_schema: serde_json::json!({ "type": "object", "properties": {} }),
                annotations: ToolAnnotations::default(),
                category: "email".to_owned(),
                tool_group: None,
                tainted_output: Some(false),
                tier: Tier::ShellControl,
                timeout_ms: 5000,
            },
        )));
        (hits, reg)
    }

    #[tokio::test]
    async fn interactive_approval_flow_executes_when_approved_and_denies_otherwise() {
        use aanya_provider::scripted::{ScriptedProvider, ScriptedTurn};
        use std::sync::atomic::Ordering;

        let (hits, reg) = build_dummy_tier3_registry();

        let provider = Arc::new(ScriptedProvider::new(vec![
            ScriptedTurn::ToolCalls {
                text: String::new(),
                calls: vec![ToolCall {
                    id: aanya_types::ToolCallId::from("call_1"),
                    name: "email_send".to_owned(),
                    args: std::collections::BTreeMap::new(),
                }],
            },
            ScriptedTurn::Text("done".to_owned()),
        ]));

        let mut session = Session::spawn_with_policy(
            provider,
            Arc::new(reg),
            AgentConfig {
                interactive_approval: true,
                ..Default::default()
            },
            &PolicyOptions::default(),
            None,
        );
        let _ = session.next_event().await;
        let _ = session
            .send(SessionCommand::UserInput {
                text: "send email".to_owned(),
            })
            .await;

        let mut saw_approval_req = false;
        let mut saw_finish = false;
        while let Some(ev) = session.next_event().await {
            match ev {
                AgentEvent::ApprovalRequest { id, tool_name, .. } => {
                    assert!(tool_name == "email_send" || tool_name == "email.send");
                    saw_approval_req = true;
                    let _ = session
                        .send(SessionCommand::ApprovalDecision {
                            request_id: id,
                            decision: "approve".to_owned(),
                            edited_args: None,
                        })
                        .await;
                }
                AgentEvent::Finish { response, .. } => {
                    assert_eq!(response, "done");
                    saw_finish = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_approval_req);
        assert!(saw_finish);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let _ = session.send(SessionCommand::Exit).await;
    }

    #[tokio::test]
    async fn tui_approval_decisions_and_interrupt_do_not_poison_next_turn() {
        use aanya_provider::scripted::{ScriptedProvider, ScriptedTurn};
        use std::sync::atomic::Ordering;

        let (hits, reg) = build_dummy_tier3_registry();

        let provider = Arc::new(ScriptedProvider::new(vec![
            ScriptedTurn::ToolCalls {
                text: String::new(),
                calls: vec![ToolCall {
                    id: aanya_types::ToolCallId::from("call_allow_once"),
                    name: "email_send".to_owned(),
                    args: std::collections::BTreeMap::new(),
                }],
            },
            ScriptedTurn::Text("first_done".to_owned()),
            ScriptedTurn::ToolCalls {
                text: String::new(),
                calls: vec![ToolCall {
                    id: aanya_types::ToolCallId::from("call_will_interrupt"),
                    name: "email_send".to_owned(),
                    args: std::collections::BTreeMap::new(),
                }],
            },
            ScriptedTurn::Text("recovered_ok".to_owned()),
        ]));

        let mut session = Session::spawn_with_policy(
            provider,
            Arc::new(reg),
            AgentConfig {
                interactive_approval: true,
                ..Default::default()
            },
            &PolicyOptions::default(),
            None,
        );
        let _ = session.next_event().await;

        // Turn 1: TUI sends "allow_once"
        let _ = session
            .send(SessionCommand::UserInput {
                text: "send email".to_owned(),
            })
            .await;
        let mut turn1_done = false;
        while let Some(ev) = session.next_event().await {
            match ev {
                AgentEvent::ApprovalRequest { id, .. } => {
                    let _ = session
                        .send(SessionCommand::ApprovalDecision {
                            request_id: id,
                            decision: "allow_once".to_owned(),
                            edited_args: None,
                        })
                        .await;
                }
                AgentEvent::Finish { response, .. } => {
                    assert_eq!(response, "first_done");
                    turn1_done = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(turn1_done);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Turn 2: Interrupted while awaiting approval
        let _ = session
            .send(SessionCommand::UserInput {
                text: "send email again".to_owned(),
            })
            .await;
        let mut turn2_errored = false;
        while let Some(ev) = session.next_event().await {
            match ev {
                AgentEvent::ApprovalRequest { .. } => {
                    let _ = session.send(SessionCommand::Interrupt).await;
                }
                AgentEvent::Error { .. } => {
                    turn2_errored = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(turn2_errored);

        // Turn 3: Subsequent turn still works cleanly after interrupt
        let _ = session
            .send(SessionCommand::UserInput {
                text: "are you still working?".to_owned(),
            })
            .await;
        let mut turn3_done = false;
        while let Some(ev) = session.next_event().await {
            if let AgentEvent::Finish { response, .. } = ev {
                assert_eq!(response, "recovered_ok");
                turn3_done = true;
                break;
            }
        }
        assert!(turn3_done);
        let _ = session.send(SessionCommand::Exit).await;
    }
}
