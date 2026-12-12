use aanya_policy::{ApprovalMode, PermissionGate, PolicyOptions, PrivacyGate};
use aanya_types::Tier;

#[test]
#[allow(clippy::too_many_lines)]
fn l3_policy_matrix_modes_and_tiers() {
    struct Case {
        tool: &'static str,
        tier: Tier,
        cmd: Option<&'static str>,
        mode: ApprovalMode,
        allow: &'static [&'static str],
        deny: &'static [&'static str],
        prefixes: &'static [&'static str],
        expected_granted: bool,
        expected_prompt: bool,
    }

    let cases = [
        Case {
            tool: "fs_read_file",
            tier: Tier::ReadOnly,
            cmd: None,
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &[],
            expected_granted: true,
            expected_prompt: false,
        },
        Case {
            tool: "fs_write_file",
            tier: Tier::WorkspaceWrite,
            cmd: None,
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &[],
            expected_granted: true,
            expected_prompt: false,
        },
        Case {
            tool: "fs_write_file",
            tier: Tier::WorkspaceWrite,
            cmd: None,
            mode: ApprovalMode::Plan,
            allow: &["fs_*"],
            deny: &[],
            prefixes: &[],
            expected_granted: false,
            expected_prompt: false,
        },
        Case {
            tool: "fs_delete_file",
            tier: Tier::DestructiveAdmin,
            cmd: None,
            mode: ApprovalMode::BypassSafe,
            allow: &["*"],
            deny: &[],
            prefixes: &[],
            expected_granted: false,
            expected_prompt: true,
        },
        Case {
            tool: "shell_run_command",
            tier: Tier::ShellControl,
            cmd: Some("git status"),
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &["git status"],
            expected_granted: true,
            expected_prompt: false,
        },
        Case {
            tool: "shell_run_command",
            tier: Tier::ShellControl,
            cmd: Some("git status --short"),
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &["git status"],
            expected_granted: true,
            expected_prompt: false,
        },
        Case {
            tool: "shell_run_command",
            tier: Tier::ShellControl,
            cmd: Some("git status && id"),
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &["git status"],
            expected_granted: false,
            expected_prompt: true,
        },
        Case {
            tool: "shell_run_command",
            tier: Tier::ShellControl,
            cmd: Some("git status; rm -rf /"),
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &["git status"],
            expected_granted: false,
            expected_prompt: true,
        },
        Case {
            tool: "shell_run_command",
            tier: Tier::ShellControl,
            cmd: Some("git status $(whoami)"),
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &["git status"],
            expected_granted: false,
            expected_prompt: true,
        },
        Case {
            tool: "shell_run_command",
            tier: Tier::ShellControl,
            cmd: Some("git status_bypass"),
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &["git status"],
            expected_granted: false,
            expected_prompt: true,
        },
        Case {
            tool: "shell_run_command",
            tier: Tier::ShellControl,
            cmd: Some("rm -rf /"),
            mode: ApprovalMode::Default,
            allow: &[],
            deny: &[],
            prefixes: &["git status"],
            expected_granted: false,
            expected_prompt: true,
        },
        Case {
            tool: "fs_read_file",
            tier: Tier::ReadOnly,
            cmd: None,
            mode: ApprovalMode::BypassSafe,
            allow: &["*"],
            deny: &["fs_read_file"],
            prefixes: &[],
            expected_granted: false,
            expected_prompt: false,
        },
    ];

    for c in cases {
        let gate = PermissionGate::new(&PolicyOptions {
            allow: c.allow.iter().map(|s| (*s).to_owned()).collect(),
            deny: c.deny.iter().map(|s| (*s).to_owned()).collect(),
            command_prefix_allowlist: c.prefixes.iter().map(|s| (*s).to_owned()).collect(),
            mode: c.mode,
            ..Default::default()
        });
        let dec = gate.check(c.tool, c.tier, c.cmd);
        assert_eq!(
            dec.granted, c.expected_granted,
            "granted mismatch for {} in {:?}: {:?}",
            c.tool, c.mode, dec
        );
        assert_eq!(
            dec.requires_prompt, c.expected_prompt,
            "prompt mismatch for {} in {:?}: {:?}",
            c.tool, c.mode, dec
        );
    }
}

#[test]
fn l3_privacy_gate_blocks_secrets_and_env_globs() {
    let Ok(gate) = PrivacyGate::new(
        &[
            "**/.env*".to_owned(),
            "**/secrets/**".to_owned(),
            "**/*.pem".to_owned(),
        ],
        &[
            "(?:AIza[0-9A-Za-z\\-_]{35})".to_owned(),
            "(?:sk-[a-zA-Z0-9]{20,})".to_owned(),
            "(?:ghp_[0-9a-zA-Z]{36})".to_owned(),
        ],
        true,
    ) else {
        unreachable!("PrivacyGate::new failed");
    };
    assert!(gate.is_local_only_path("./.env.local"));
    assert!(gate.is_local_only_path("config/secrets/prod.toml"));
    assert!(gate.is_local_only_path("certs/key.pem"));
    assert!(!gate.is_local_only_path("src/lib.rs"));
    assert_eq!(
        gate.detect_secrets("token=AIzaSyDummyKeyValueForTesting1234567890123")
            .len(),
        1
    );
    assert_eq!(
        gate.detect_secrets("api=sk-test1234567890abcdef1234").len(),
        1
    );
}

#[test]
fn l3_unknown_tool_fails_closed_and_write_roots_escalate() {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    let mut overrides = BTreeMap::new();
    overrides.insert("fs.write_file".to_owned(), Tier::WorkspaceWrite);
    overrides.insert("fs.batch_operations".to_owned(), Tier::WorkspaceWrite);
    overrides.insert("fs.delete".to_owned(), Tier::DestructiveAdmin);

    let gate = PermissionGate::new(&PolicyOptions {
        mode: ApprovalMode::Default,
        tool_tier_overrides: overrides,
        write_roots: vec![PathBuf::from("/tmp/fam_ws_only")],
        strict_unknown_tools: true,
        ..Default::default()
    });

    // Unknown tool fails closed to Tier 3 and requires prompt in Default mode
    assert_eq!(
        gate.resolve_tier_fail_closed("brand_new_tool", None),
        Tier::ShellControl
    );
    let unknown_dec = gate.check_tool_with_context(
        "brand_new_tool",
        None,
        Tier::ReadOnly,
        None,
        false,
        &[],
        &[],
    );
    assert!(!unknown_dec.granted);
    assert!(unknown_dec.requires_prompt);
    assert_eq!(unknown_dec.tier, Tier::ShellControl);

    // Write inside write root stays Tier 1 (auto-approved)
    let in_root = gate.check_tool_with_context(
        "fs_write_file",
        Some("fs.write_file"),
        Tier::WorkspaceWrite,
        None,
        true,
        &[Path::new("/tmp/fam_ws_only/out.txt")],
        &[],
    );
    assert!(in_root.granted);
    assert_eq!(in_root.tier, Tier::WorkspaceWrite);

    // Write outside write root escalates Tier 1 -> Tier 2 (requires prompt)
    let out_root = gate.check_tool_with_context(
        "fs_write_file",
        Some("fs.write_file"),
        Tier::WorkspaceWrite,
        None,
        true,
        &[Path::new("/tmp/outside_root/out.txt")],
        &[],
    );
    assert!(!out_root.granted);
    assert!(out_root.requires_prompt);
    assert_eq!(out_root.tier, Tier::PromptWrite);

    // batch_operations containing a delete sub-op is blocked at Tier 4
    let batch_delete = gate.check_tool_with_context(
        "fs_batch_operations",
        Some("fs.batch_operations"),
        Tier::WorkspaceWrite,
        None,
        true,
        &[],
        &[
            ("write", Some(Path::new("/tmp/fam_ws_only/a.txt"))),
            ("delete", Some(Path::new("/tmp/fam_ws_only/b.txt"))),
        ],
    );
    assert!(!batch_delete.granted);
    assert_eq!(batch_delete.tier, Tier::DestructiveAdmin);
    assert!(batch_delete.reason.contains("delete"));
}
