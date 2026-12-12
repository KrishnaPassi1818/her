use aanya_config::{LoadConfigOptions, load_config};
use aanya_desktop_core::register_all_desktop_tools;
use aanya_sandbox_core::WorkspaceRoot;
use aanya_session::CheckpointManager;
use aanya_tools::ToolRegistry;
use aanya_tools_code::TestRunTool;
use aanya_tools_db::SqlQueryTool;
use aanya_tools_email::{EmailBackend, FixtureMailboxBackend, register_email_tools};
use aanya_tools_fs::{
    DeleteFileTool, EditFileTool, FileInfoTool, FsUndoTool, GlobTool, ListDirTool, MoveFileTool,
    ReadFileTool, WriteFileTool,
};
use aanya_tools_git::GitTool;
use aanya_tools_office::DocxReadTool;
use aanya_tools_search::GrepTool;
use aanya_tools_shell::RunCommandTool;
use aanya_tools_web::HttpRequestTool;
use aanya_types::Tier;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn l2_every_registered_and_server_tool_has_explicit_policy_tier()
-> Result<(), Box<dyn std::error::Error>> {
    let root = repo_root();
    let cfg = load_config(&LoadConfigOptions {
        defaults_dir: Some(root.join("config")),
        global_dir: None,
        project_dir: None,
        ..Default::default()
    })?;

    let overrides = &cfg.policy.tool_tier_overrides;
    let tmp = tempfile::tempdir()?;
    let ws = Arc::new(WorkspaceRoot::open(tmp.path())?);
    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(ReadFileTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(WriteFileTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(EditFileTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(GlobTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(ListDirTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(FileInfoTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(MoveFileTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(DeleteFileTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(FsUndoTool::new(Arc::new(std::sync::Mutex::new(
        CheckpointManager::new(),
    )))));
    reg.register(Arc::new(GrepTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(RunCommandTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(GitTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(TestRunTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(HttpRequestTool::new(Vec::new())));
    reg.register(Arc::new(SqlQueryTool::new(Arc::clone(&ws))));
    reg.register(Arc::new(DocxReadTool::new(Arc::clone(&ws))));
    aanya_browser::register_webdriver_browser_tools(&mut reg, ws);
    let email_backend: Arc<dyn EmailBackend> =
        Arc::new(FixtureMailboxBackend::new(Vec::new(), Vec::new()));
    register_email_tools(&mut reg, email_backend);
    let platform: Arc<dyn aanya_platform::PlatformBackend> =
        Arc::from(aanya_platform::default_backend());
    register_all_desktop_tools(&mut reg, &platform, None, Vec::new(), Vec::new());

    let mut missing = Vec::new();
    for spec in reg.specs() {
        if !overrides.contains_key(&spec.name) && !overrides.contains_key(&spec.alias) {
            missing.push(format!("native:{} ({})", spec.name, spec.alias));
        }
    }

    for td in aanya_fs::tools::all_tool_definitions() {
        let key = format!("fs.{}", td.name);
        if !overrides.contains_key(&key) {
            missing.push(key);
        }
    }

    for td in aanya_sandbox::tools::all_tool_definitions() {
        let key = format!("sandbox.{}", td.name);
        if !overrides.contains_key(&key) {
            missing.push(key);
        }
    }

    for td in aanya_desktop::tools::all_tool_definitions() {
        let key = format!("desktop.{}", td.name);
        if !overrides.contains_key(&key) {
            missing.push(key);
        }
    }

    let anarc_raw = std::fs::read_to_string(root.join("docs/integration/anarc-tools-list.json"))?;
    let anarc_json: serde_json::Value = serde_json::from_str(&anarc_raw)?;
    let anarc_tools = anarc_json
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
        .ok_or("invalid anarc-tools-list.json")?;
    let mut canonical_browser = BTreeSet::new();
    for t in anarc_tools {
        if let Some(name) = t.get("name").and_then(|n| n.as_str()) {
            let dot_key = format!("browser.{name}");
            let underscore_key = format!("browser_{name}");
            canonical_browser.insert(dot_key.clone());
            canonical_browser.insert(underscore_key.clone());
            if !overrides.contains_key(&dot_key) && !overrides.contains_key(&underscore_key) {
                missing.push(underscore_key);
            }
        }
    }

    for wd_name in aanya_browser::webdriver_tool_names() {
        canonical_browser.insert((*wd_name).to_owned());
    }

    assert!(
        missing.is_empty(),
        "Tools missing explicit tier in config/policy.toml: {missing:?}"
    );

    // Ensure obsolete semantic browser keys (G3/G6) are cleaned up.
    let stale_browser: Vec<&String> = overrides
        .keys()
        .filter(|k| k.starts_with("browser") && !canonical_browser.contains(*k))
        .collect();
    assert!(
        stale_browser.is_empty(),
        "Obsolete browser keys still present in config/policy.toml: {stale_browser:?}"
    );

    Ok(())
}

#[test]
fn l3_unknown_tool_tier_fails_closed_to_tier3() -> Result<(), Box<dyn std::error::Error>> {
    let root = repo_root();
    let cfg = load_config(&LoadConfigOptions {
        defaults_dir: Some(root.join("config")),
        global_dir: None,
        project_dir: None,
        ..Default::default()
    })?;
    let gate = aanya_policy::PermissionGate::new(&aanya_policy::PolicyOptions {
        allow: cfg.policy.allow.clone(),
        deny: cfg.policy.deny.clone(),
        command_prefix_allowlist: cfg.policy.command_prefix_allowlist.clone(),
        mode: aanya_policy::ApprovalMode::Default,
        tool_tier_overrides: cfg.policy.tool_tier_overrides.clone(),
        write_roots: Vec::new(),
        strict_unknown_tools: true,
    });
    assert_eq!(
        gate.resolve_tier_fail_closed("brand_new_unlisted_tool", None),
        Tier::ShellControl
    );
    let dec = gate.check_tool_with_context(
        "brand_new_unlisted_tool",
        None,
        Tier::ReadOnly,
        None,
        false,
        &[],
        &[],
    );
    assert!(!dec.granted);
    assert!(dec.requires_prompt);
    assert_eq!(dec.tier, Tier::ShellControl);
    assert!(
        !cfg.policy
            .tool_tier_overrides
            .contains_key("browser_execute_script"),
        "G3 mismatch: stale browser_execute_script still in config/policy.toml"
    );
    Ok(())
}
