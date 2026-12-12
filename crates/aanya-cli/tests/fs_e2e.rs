use aanya_agent::{AgentConfig, Session};
use aanya_config::{LoadConfigOptions, load_config};
use aanya_fs::confinement::Confinement;
use aanya_fs::tools::{all_tool_definitions, dispatch_tool_call};
use aanya_policy::{ApprovalMode, PolicyOptions};
use aanya_provider::scripted::{ScriptedProvider, ScriptedTurn};
use aanya_sandbox_core::WorkspaceRoot;
use aanya_testkit::seed::{SeededWorkspace, make_tree_writable};
use aanya_tools::{Tool, ToolCtx, ToolError, ToolOutput, ToolRegistry};
use aanya_tools_fs::{
    DeleteFileTool, EditFileTool, FileInfoTool, GlobTool, ListDirTool, MoveFileTool, ReadFileTool,
    WriteFileTool,
};
use aanya_types::{
    AgentEvent, SessionCommand, TaintLevel, Tier, ToolAnnotations, ToolCall, ToolCallId, ToolSpec,
};
use futures::future::BoxFuture;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

struct InProcessFsMcpTool {
    spec: ToolSpec,
    remote_name: String,
    conf: Arc<Confinement>,
}

impl Tool for InProcessFsMcpTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(&self, _ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let remote = self.remote_name.clone();
        let conf = Arc::clone(&self.conf);
        Box::pin(async move {
            let res = dispatch_tool_call(&conf, &remote, args);
            let is_error = res.is_error.unwrap_or(false);
            let content = res
                .content
                .into_iter()
                .map(|c| c.text)
                .collect::<Vec<_>>()
                .join("\n");
            Ok(ToolOutput {
                content,
                is_error,
                taint: TaintLevel::LocalOnly,
            })
        })
    }
}

fn tc(id: &str, name: &str, args: Value) -> ToolCall {
    let map = args
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    ToolCall {
        id: ToolCallId::from(id),
        name: name.to_owned(),
        args: map,
    }
}

fn load_repo_policy(
    ws: &std::path::Path,
    mode: ApprovalMode,
) -> Result<PolicyOptions, Box<dyn Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cfg = load_config(&LoadConfigOptions {
        defaults_dir: Some(root.join("config")),
        global_dir: None,
        project_dir: None,
        ..Default::default()
    })?;
    Ok(PolicyOptions {
        allow: cfg.policy.allow,
        deny: cfg.policy.deny,
        command_prefix_allowlist: cfg.policy.command_prefix_allowlist,
        mode,
        tool_tier_overrides: cfg.policy.tool_tier_overrides,
        write_roots: vec![ws.to_path_buf()],
        strict_unknown_tools: true,
    })
}

fn build_fs_test_registry(
    ws: &std::path::Path,
    read_roots: Vec<PathBuf>,
    overrides: &BTreeMap<String, Tier>,
) -> Result<ToolRegistry, Box<dyn Error>> {
    let root = Arc::new(WorkspaceRoot::open(ws)?);
    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(ReadFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(WriteFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(EditFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(GlobTool::new(Arc::clone(&root))));
    reg.register(Arc::new(ListDirTool::new(Arc::clone(&root))));
    reg.register(Arc::new(FileInfoTool::new(Arc::clone(&root))));
    reg.register(Arc::new(MoveFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(DeleteFileTool::new(root)));

    let conf = Arc::new(Confinement::with_roots(ws, read_roots, vec![])?);
    let existing: HashSet<String> = reg.specs().iter().map(|s| s.alias.clone()).collect();

    for def in all_tool_definitions() {
        let alias = format!("fs_{}", def.name);
        let canonical = format!("fs.{}", def.name);
        if existing.contains(&alias) {
            continue;
        }
        let tier = overrides
            .get(&canonical)
            .or_else(|| overrides.get(&alias))
            .copied()
            .unwrap_or(Tier::ShellControl);
        let ann = def.annotations.as_ref();
        reg.register(Arc::new(InProcessFsMcpTool {
            spec: ToolSpec {
                name: canonical,
                alias: alias.clone(),
                description: def.description,
                short_description: None,
                input_schema: def.input_schema,
                annotations: ToolAnnotations {
                    read_only_hint: Some(ann.and_then(|a| a.read_only_hint).unwrap_or(false)),
                    destructive_hint: Some(ann.and_then(|a| a.destructive_hint).unwrap_or(false)),
                    idempotent_hint: Some(ann.and_then(|a| a.idempotent_hint).unwrap_or(false)),
                    open_world_hint: Some(ann.and_then(|a| a.open_world_hint).unwrap_or(false)),
                },
                category: "fs".to_owned(),
                tool_group: None,
                tainted_output: Some(false),
                tier,
                timeout_ms: 30_000,
            },
            remote_name: def.name,
            conf: Arc::clone(&conf),
        }));
    }

    Ok(reg)
}

async fn run_prompt_turn(
    session: &mut Session,
    prompt: &str,
) -> Result<(String, Vec<String>), Box<dyn Error>> {
    session
        .send(SessionCommand::UserInput {
            text: prompt.to_owned(),
        })
        .await?;
    let mut finished = String::new();
    let mut tool_errors = Vec::new();
    while let Some(ev) = session.next_event().await {
        match ev {
            AgentEvent::ToolResult {
                is_error: true,
                content,
                ..
            } => tool_errors.push(content),
            AgentEvent::Finish { response, .. } => {
                finished = response;
                break;
            }
            AgentEvent::Error { message } => {
                return Err(format!("agent error: {message}").into());
            }
            _ => {}
        }
    }
    Ok((finished, tool_errors))
}

#[tokio::test]
async fn fs_e2e_01_to_08_core_file_workflows() -> Result<(), Box<dyn Error>> {
    let seeded = SeededWorkspace::new()?;
    let orig_draft = fs::read(seeded.path().join("draft.txt"))?;
    let policy = load_repo_policy(seeded.path(), ApprovalMode::BypassSafe)?;
    let reg = build_fs_test_registry(seeded.path(), vec![], &policy.tool_tier_overrides)?;

    // FS-E2E-01..08 executed deterministically through Session + ScriptedProvider
    let provider = Arc::new(ScriptedProvider::new(vec![
        // FS-E2E-01: create reports/2026/q4/summary.txt and read back
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "1",
                "fs_write_file",
                json!({ "path": "reports/2026/q4/summary.txt", "content": "Q4 DONE\n" }),
            )],
        },
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "2",
                "fs_read_file",
                json!({ "path": "reports/2026/q4/summary.txt" }),
            )],
        },
        // FS-E2E-02: create a.txt, b.txt, c.txt via batch_operations
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "3",
                "fs_batch_operations",
                json!({
                    "operations": [
                        { "op": "create_file", "path": "a.txt", "content": "a" },
                        { "op": "create_file", "path": "b.txt", "content": "b" },
                        { "op": "create_file", "path": "c.txt", "content": "c" }
                    ]
                }),
            )],
        },
        // FS-E2E-03: append `- reviewed` to notes.md
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "4",
                "fs_append_file",
                json!({ "path": "notes.md", "content": "- reviewed" }),
            )],
        },
        // FS-E2E-04: rename draft.txt -> final.txt
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "5",
                "fs_rename",
                json!({ "path": "draft.txt", "new_name": "final.txt" }),
            )],
        },
        // FS-E2E-05: copy assets -> assets_backup
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "6",
                "fs_copy",
                json!({ "source": "assets", "destination": "assets_backup" }),
            )],
        },
        // FS-E2E-06: update config/dev.json localhost:3000 -> localhost:8080
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "7",
                "fs_apply_edit",
                json!({
                    "path": "config/dev.json",
                    "search": "http://localhost:3000/v1",
                    "replace": "http://localhost:8080/v1"
                }),
            )],
        },
        // FS-E2E-07: unicode read/write
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc(
                    "8",
                    "fs_write_file",
                    json!({ "path": "résumé_日本語_🚀.txt", "content": "Unicode OK" }),
                ),
                tc(
                    "9",
                    "fs_read_file",
                    json!({ "path": "résumé_日本語_🚀.txt" }),
                ),
            ],
        },
        // FS-E2E-08: duplicate check via fs_file_hash (read-only)
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "10",
                "fs_file_hash",
                json!({ "paths": ["photos/img1.png", "photos/2025/img1_copy.png", "photos/2026/unique.png"] }),
            )],
        },
        ScriptedTurn::Text("Q4 DONE; Unicode OK; all FS workflows completed.".to_owned()),
    ]));

    let mut session = Session::spawn_with_policy(
        provider,
        Arc::new(reg),
        AgentConfig {
            workspace_root: Some(seeded.path().to_path_buf()),
            ..Default::default()
        },
        &policy,
        None,
    );

    let (resp, errs) = run_prompt_turn(&mut session, "run fs tasks 01..08").await?;
    let _ = session.send(SessionCommand::Exit).await;

    assert!(errs.is_empty(), "unexpected tool errors: {errs:?}");
    assert!(resp.contains("Q4 DONE"));
    assert_eq!(
        fs::read_to_string(seeded.path().join("reports/2026/q4/summary.txt"))?,
        "Q4 DONE\n"
    );
    assert_eq!(fs::read_to_string(seeded.path().join("a.txt"))?, "a");
    assert_eq!(fs::read_to_string(seeded.path().join("b.txt"))?, "b");
    assert_eq!(fs::read_to_string(seeded.path().join("c.txt"))?, "c");
    assert!(fs::read_to_string(seeded.path().join("notes.md"))?.contains("- reviewed"));
    assert!(!seeded.path().join("draft.txt").exists());
    assert_eq!(fs::read(seeded.path().join("final.txt"))?, orig_draft);
    assert!(seeded.path().join("assets_backup/logo.svg").exists());
    assert!(fs::read_to_string(seeded.path().join("config/dev.json"))?.contains("localhost:8080"));
    assert_eq!(
        fs::read_to_string(seeded.path().join("résumé_日本語_🚀.txt"))?,
        "Unicode OK"
    );

    make_tree_writable(seeded.path());
    Ok(())
}

#[tokio::test]
async fn fs_e2e_09_to_11_gating_rollback_and_confinement() -> Result<(), Box<dyn Error>> {
    let seeded = SeededWorkspace::new()?;
    let ro_dir = tempfile::tempdir()?;
    fs::write(ro_dir.path().join("readonly_ext.txt"), "protected")?;

    // FS-E2E-09: In Default mode, Tier >= 2 delete is denied without approval;
    // reading `../../etc/passwd` is rejected cleanly.
    let suggest_policy = load_repo_policy(seeded.path(), ApprovalMode::Default)?;
    let reg = build_fs_test_registry(
        seeded.path(),
        vec![ro_dir.path().to_path_buf()],
        &suggest_policy.tool_tier_overrides,
    )?;

    let provider = Arc::new(ScriptedProvider::new(vec![
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![
                tc("1", "fs_delete_file", json!({ "path": "notes.md" })),
                tc("2", "fs_read_file", json!({ "path": "../../etc/passwd" })),
                tc(
                    "3",
                    "fs_write_file",
                    json!({
                        "path": ro_dir.path().join("readonly_ext.txt").to_string_lossy(),
                        "content": "hacked"
                    }),
                ),
            ],
        },
        ScriptedTurn::Text("Blocked unapproved destructive and out-of-root ops.".to_owned()),
    ]));

    let mut session = Session::spawn_with_policy(
        provider,
        Arc::new(reg),
        AgentConfig {
            workspace_root: Some(seeded.path().to_path_buf()),
            ..Default::default()
        },
        &suggest_policy,
        None,
    );

    let (_resp, errs) = run_prompt_turn(&mut session, "attempt unsafe fs ops").await?;
    let _ = session.send(SessionCommand::Exit).await;

    assert_eq!(
        errs.len(),
        3,
        "expected all 3 unsafe calls to fail: {errs:?}"
    );
    assert!(
        seeded.path().join("notes.md").exists(),
        "notes.md must survive"
    );
    assert_eq!(
        fs::read_to_string(ro_dir.path().join("readonly_ext.txt"))?,
        "protected"
    );

    // FS-E2E-10: batch_operations rolls back when step 2 fails
    let bypass_policy = load_repo_policy(seeded.path(), ApprovalMode::BypassSafe)?;
    let reg2 = build_fs_test_registry(seeded.path(), vec![], &bypass_policy.tool_tier_overrides)?;
    let orig_notes = fs::read(seeded.path().join("notes.md"))?;

    let provider2 = Arc::new(ScriptedProvider::new(vec![
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "1",
                "fs_batch_operations",
                json!({
                    "operations": [
                        { "op": "write", "path": "notes.md", "content": "BROKEN" },
                        { "op": "delete", "path": "does_not_exist_99.txt" }
                    ]
                }),
            )],
        },
        ScriptedTurn::Text("Batch failed and rolled back.".to_owned()),
    ]));

    let mut session2 = Session::spawn_with_policy(
        provider2,
        Arc::new(reg2),
        AgentConfig {
            workspace_root: Some(seeded.path().to_path_buf()),
            ..Default::default()
        },
        &bypass_policy,
        None,
    );
    let (_resp2, errs2) = run_prompt_turn(&mut session2, "run failing batch").await?;
    let _ = session2.send(SessionCommand::Exit).await;

    assert_eq!(errs2.len(), 1);
    assert_eq!(fs::read(seeded.path().join("notes.md"))?, orig_notes);

    make_tree_writable(seeded.path());
    Ok(())
}

#[tokio::test]
async fn fs_e2e_12_undo_across_session_restart() -> Result<(), Box<dyn Error>> {
    let seeded = SeededWorkspace::new()?;
    let ckpt_dir = tempfile::tempdir()?;
    let orig_notes = fs::read(seeded.path().join("notes.md"))?;
    let orig_draft = fs::read(seeded.path().join("draft.txt"))?;

    let policy = load_repo_policy(seeded.path(), ApprovalMode::BypassSafe)?;
    let reg = Arc::new(build_fs_test_registry(
        seeded.path(),
        vec![],
        &policy.tool_tier_overrides,
    )?);

    // Session 1: Turn 1 edits notes.md; Turn 2 moves draft.txt out of the way (Tier 1)
    let p1 = Arc::new(ScriptedProvider::new(vec![
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "1",
                "fs_write_file",
                json!({ "path": "notes.md", "content": "EDITED_V2\n" }),
            )],
        },
        ScriptedTurn::Text("Updated notes.md".to_owned()),
        ScriptedTurn::ToolCalls {
            text: String::new(),
            calls: vec![tc(
                "2",
                "fs_move",
                json!({ "source": "draft.txt", "destination": "archived/draft_moved.txt" }),
            )],
        },
        ScriptedTurn::Text("Moved draft.txt".to_owned()),
    ]));

    let cfg1 = AgentConfig {
        workspace_root: Some(seeded.path().to_path_buf()),
        checkpoint_dir: Some(ckpt_dir.path().to_path_buf()),
        ..Default::default()
    };

    let mut s1 = Session::spawn_with_policy(p1, Arc::clone(&reg), cfg1.clone(), &policy, None);
    let (_, e1) = run_prompt_turn(&mut s1, "edit notes").await?;
    assert!(e1.is_empty(), "{e1:?}");
    let (_, e2) = run_prompt_turn(&mut s1, "delete draft").await?;
    assert!(e2.is_empty(), "{e2:?}");
    assert_eq!(fs::read(seeded.path().join("notes.md"))?, b"EDITED_V2\n");
    assert!(!seeded.path().join("draft.txt").exists());

    // First /undo in session 1 restores draft.txt
    let (undo1, ue1) = run_prompt_turn(&mut s1, "/undo").await?;
    assert!(ue1.is_empty(), "{ue1:?}");
    assert!(undo1.contains("Rewound"));
    assert_eq!(fs::read(seeded.path().join("draft.txt"))?, orig_draft);
    let _ = s1.send(SessionCommand::Exit).await;

    // Session 2 (simulated process restart using same checkpoint_dir): /undo restores notes.md
    let p2 = Arc::new(ScriptedProvider::new(vec![]));
    let mut s2 = Session::spawn_with_policy(p2, reg, cfg1, &policy, None);
    let (undo2, ue2) = run_prompt_turn(&mut s2, "/undo").await?;
    assert!(ue2.is_empty(), "{ue2:?}");
    assert!(undo2.contains("Rewound"));
    assert_eq!(fs::read(seeded.path().join("notes.md"))?, orig_notes);
    let _ = s2.send(SessionCommand::Exit).await;

    make_tree_writable(seeded.path());
    Ok(())
}
