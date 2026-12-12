//! 5-tier permission gate, approval modes, privacy gate, taint tracking, and secrets (`R-P3-03`, `R-P3-06`).

pub mod privacy;
pub mod secrets;

use globset::{Glob, GlobSet, GlobSetBuilder};
use her_types::Tier;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

pub use privacy::PrivacyGate;
pub use secrets::SecretValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApprovalMode {
    #[default]
    Default,
    AcceptEdits,
    Plan,
    BypassSafe,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionDecision {
    pub granted: bool,
    pub requires_prompt: bool,
    pub tier: Tier,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct PolicyOptions {
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    pub command_prefix_allowlist: Vec<String>,
    pub mode: ApprovalMode,
    pub tool_tier_overrides: BTreeMap<String, Tier>,
    pub write_roots: Vec<PathBuf>,
    pub strict_unknown_tools: bool,
}

pub struct PermissionGate {
    allow_globs: GlobSet,
    deny_globs: GlobSet,
    command_prefixes: Vec<String>,
    mode: ApprovalMode,
    tool_tier_overrides: BTreeMap<String, Tier>,
    write_roots: Vec<PathBuf>,
    strict_unknown_tools: bool,
    session_grants: BTreeSet<String>,
    paused_reason: Option<String>,
    tainted_reason: Option<String>,
}

fn compile_globs(patterns: &[String]) -> GlobSet {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        if let Ok(g) = Glob::new(p) {
            b.add(g);
        }
    }
    b.build().unwrap_or_else(|_| GlobSet::empty())
}

fn canonicalize_write_root(root: &Path) -> PathBuf {
    std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

fn normalize_target_for_root_check(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    // Reject explicit parent-dir components if unresolved, otherwise resolve via filesystem.
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }
    let mut missing_tail = Vec::new();
    let mut existing: Option<&Path> = None;
    for anc in path.ancestors() {
        if anc.exists() {
            existing = Some(anc);
            break;
        }
        if let Some(name) = anc.file_name() {
            missing_tail.push(name.to_os_string());
        } else if matches!(anc.components().next_back(), Some(Component::ParentDir)) {
            return None;
        }
    }
    let mut resolved = match existing {
        Some(anc) => std::fs::canonicalize(anc).ok()?,
        None => std::env::current_dir()
            .ok()
            .and_then(|d| std::fs::canonicalize(d).ok())?,
    };
    if !path.is_absolute() && existing.is_none() {
        // Resolve relative path components strictly without escaping cwd.
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::Normal(seg) => resolved.push(seg),
                Component::ParentDir => {
                    if !resolved.pop() {
                        return None;
                    }
                }
                Component::RootDir | Component::Prefix(_) => return None,
            }
        }
        return Some(resolved);
    }
    for seg in missing_tail.into_iter().rev() {
        resolved.push(seg);
    }
    Some(resolved)
}

/// Parses a simple command line into argv tokens without invoking a shell.
/// Returns `None` if the command is empty, has unclosed quotes, or contains shell
/// metacharacters (`;`, `&`, `|`, `<`, `>`, `` ` ``, `$`, `(`, `)`, `{`, `}`, newlines).
pub fn parse_safe_argv(command: &str) -> Option<Vec<String>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Quote {
        None,
        Single,
        Double,
    }

    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut quote = Quote::None;
    let mut chars = trimmed.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Quote::None => match ch {
                ';' | '&' | '|' | '<' | '>' | '`' | '$' | '(' | ')' | '{' | '}' | '\n' | '\r' => {
                    return None;
                }
                '\'' => {
                    quote = Quote::Single;
                    has_token = true;
                }
                '"' => {
                    quote = Quote::Double;
                    has_token = true;
                }
                '\\' => {
                    let next = chars.next()?;
                    if next == '\n' || next == '\r' {
                        return None;
                    }
                    current.push(next);
                    has_token = true;
                }
                c if c.is_whitespace() => {
                    if has_token {
                        tokens.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                }
                c => {
                    current.push(c);
                    has_token = true;
                }
            },
            Quote::Single => {
                if ch == '\'' {
                    quote = Quote::None;
                } else {
                    current.push(ch);
                }
            }
            Quote::Double => match ch {
                '"' => quote = Quote::None,
                '`' | '$' => return None,
                '\\' => {
                    let next = chars.next()?;
                    current.push(next);
                }
                c => current.push(c),
            },
        }
    }

    if quote != Quote::None {
        return None;
    }
    if has_token {
        tokens.push(current);
    }
    (!tokens.is_empty()).then_some(tokens)
}

/// Checks whether `command` parses cleanly into argv without shell metacharacters
/// and begins with the exact token sequence of an allowlisted command prefix.
pub fn matches_command_allowlist(command: &str, prefixes: &[String]) -> bool {
    let Some(cmd_tokens) = parse_safe_argv(command) else {
        return false;
    };
    prefixes.iter().any(|prefix| {
        parse_safe_argv(prefix).is_some_and(|prefix_tokens| {
            cmd_tokens.len() >= prefix_tokens.len()
                && cmd_tokens.get(..prefix_tokens.len()) == Some(prefix_tokens.as_slice())
        })
    })
}

fn escalate_tier(tier: Tier) -> Tier {
    match tier {
        Tier::ReadOnly => Tier::WorkspaceWrite,
        Tier::WorkspaceWrite => Tier::PromptWrite,
        Tier::PromptWrite => Tier::ShellControl,
        Tier::ShellControl | Tier::DestructiveAdmin => Tier::DestructiveAdmin,
    }
}

/// Parses `HER_WRITE_ROOTS` (falling back to `AANYA_WRITE_ROOTS` / `FAM_WRITE_ROOTS`) together with the workspace root.
pub fn collect_write_roots(workspace_root: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(ws) = workspace_root {
        roots.push(canonicalize_write_root(ws));
    }
    if let Ok(raw) = std::env::var("HER_WRITE_ROOTS")
        .or_else(|_| std::env::var("AANYA_WRITE_ROOTS"))
        .or_else(|_| std::env::var("FAM_WRITE_ROOTS"))
    {
        for part in std::env::split_paths(&raw) {
            if !part.as_os_str().is_empty() {
                let canon = canonicalize_write_root(&part);
                if !roots.contains(&canon) {
                    roots.push(canon);
                }
            }
        }
    }
    roots
}

impl PermissionGate {
    pub fn new(opts: &PolicyOptions) -> Self {
        let write_roots = opts
            .write_roots
            .iter()
            .map(|p| canonicalize_write_root(p))
            .collect();
        Self {
            allow_globs: compile_globs(&opts.allow),
            deny_globs: compile_globs(&opts.deny),
            command_prefixes: opts.command_prefix_allowlist.clone(),
            mode: opts.mode,
            tool_tier_overrides: opts.tool_tier_overrides.clone(),
            write_roots,
            strict_unknown_tools: opts.strict_unknown_tools,
            session_grants: BTreeSet::new(),
            paused_reason: None,
            tainted_reason: None,
        }
    }

    pub fn set_pause_all(&mut self, paused: bool, reason: Option<String>) {
        self.paused_reason =
            if paused {
                Some(reason.unwrap_or_else(|| {
                    "Execution paused by panic kill switch (pause_all)".to_owned()
                }))
            } else {
                None
            };
    }

    pub fn is_paused(&self) -> bool {
        self.paused_reason.is_some()
    }

    pub fn set_tainted(&mut self, tainted: bool, reason: Option<String>) {
        self.tainted_reason = if tainted {
            Some(reason.unwrap_or_else(|| "tainted output".to_owned()))
        } else {
            None
        };
    }

    pub fn is_tainted(&self) -> bool {
        self.tainted_reason.is_some()
    }

    pub fn grant_session(&mut self, pattern: impl Into<String>) {
        self.session_grants.insert(pattern.into());
    }

    fn lookup_override(&self, tool_name: &str, canonical_name: Option<&str>) -> Option<Tier> {
        if let Some(&t) = self.tool_tier_overrides.get(tool_name) {
            return Some(t);
        }
        if let Some(canon) = canonical_name
            && let Some(&t) = self.tool_tier_overrides.get(canon)
        {
            return Some(t);
        }
        let dotted = tool_name.replacen('_', ".", 1);
        if let Some(&t) = self.tool_tier_overrides.get(&dotted) {
            return Some(t);
        }
        if let Some(canon) = canonical_name {
            let underscored = canon.replace('.', "_");
            if let Some(&t) = self.tool_tier_overrides.get(&underscored) {
                return Some(t);
            }
        }
        None
    }

    /// Resolves the effective tier for a tool. Unknown tools fail closed to Tier 3 when strict
    /// policy checking is active (or via `resolve_tier_fail_closed`).
    pub fn resolve_tier(
        &self,
        tool_name: &str,
        canonical_name: Option<&str>,
        fallback_tier: Tier,
    ) -> (Tier, bool) {
        if let Some(override_tier) = self.lookup_override(tool_name, canonical_name) {
            let effective =
                if fallback_tier == Tier::DestructiveAdmin || tool_name.starts_with("admin") {
                    Tier::DestructiveAdmin
                } else {
                    override_tier
                };
            return (effective, false);
        }

        if self.strict_unknown_tools {
            tracing::warn!(
                target: "policy.unknown_tool",
                tool = %tool_name,
                canonical = ?canonical_name,
                "policy.unknown_tool: failing closed to Tier 3 (ShellControl)"
            );
            return (Tier::ShellControl.max(fallback_tier), true);
        }

        (fallback_tier, true)
    }

    /// Resolves a tool tier strictly from configured overrides, failing closed to Tier 3.
    pub fn resolve_tier_fail_closed(&self, tool_name: &str, canonical_name: Option<&str>) -> Tier {
        if let Some(t) = self.lookup_override(tool_name, canonical_name) {
            if tool_name.starts_with("admin") {
                Tier::DestructiveAdmin
            } else {
                t
            }
        } else {
            tracing::warn!(
                target: "policy.unknown_tool",
                tool = %tool_name,
                canonical = ?canonical_name,
                "policy.unknown_tool: failing closed to Tier 3 (ShellControl)"
            );
            Tier::ShellControl
        }
    }

    /// Returns `true` if `write_roots` is empty or `path` resolves inside at least one write root.
    pub fn is_within_write_roots(&self, path: &Path) -> bool {
        if self.write_roots.is_empty() {
            return true;
        }
        let candidate = if path.is_absolute() {
            path.to_path_buf()
        } else if let Some(first_root) = self.write_roots.first() {
            first_root.join(path)
        } else {
            return false;
        };
        let Some(resolved) = normalize_target_for_root_check(&candidate) else {
            return false;
        };
        self.write_roots.iter().any(|r| resolved.starts_with(r))
    }

    pub fn check(
        &self,
        tool_name: &str,
        tier: Tier,
        command_arg: Option<&str>,
    ) -> PermissionDecision {
        // 0. Global kill switch (pause_all / her panic)
        if let Some(reason) = &self.paused_reason {
            return PermissionDecision {
                granted: false,
                requires_prompt: false,
                tier,
                reason: reason.clone(),
            };
        }

        // 1. Explicit deny always wins
        if self.deny_globs.is_match(tool_name) {
            return PermissionDecision {
                granted: false,
                requires_prompt: false,
                tier,
                reason: format!("tool '{tool_name}' matched explicit deny policy"),
            };
        }

        // 2. Plan mode blocks all write/shell/admin tools
        if self.mode == ApprovalMode::Plan && tier >= Tier::WorkspaceWrite {
            return PermissionDecision {
                granted: false,
                requires_prompt: false,
                tier,
                reason: "plan mode prohibits mutating tools".to_owned(),
            };
        }

        // 3. Admin / Tier 4 is NEVER auto-approved
        let is_admin = tier == Tier::DestructiveAdmin || tool_name.starts_with("admin");
        if is_admin {
            return PermissionDecision {
                granted: false,
                requires_prompt: true,
                tier: Tier::DestructiveAdmin,
                reason: "Tier 4 / admin action requires explicit typed confirmation".to_owned(),
            };
        }

        // 4. Explicit allow glob
        if self.allow_globs.is_match(tool_name) {
            return PermissionDecision {
                granted: true,
                requires_prompt: false,
                tier,
                reason: "allowed by policy".to_owned(),
            };
        }

        // 5. Tier 3 command argv allowlist (rejects shell metacharacters and partial token prefixes)
        if tier == Tier::ShellControl
            && let Some(cmd) = command_arg
            && matches_command_allowlist(cmd, &self.command_prefixes)
        {
            return PermissionDecision {
                granted: true,
                requires_prompt: false,
                tier,
                reason: "command matched argv allowlist".to_owned(),
            };
        }

        // 6. Session grants
        if self.session_grants.contains("*") || self.session_grants.contains(tool_name) {
            return PermissionDecision {
                granted: true,
                requires_prompt: false,
                tier,
                reason: "granted for current session".to_owned(),
            };
        }

        // 7. Tier + mode defaults
        let auto = match tier {
            Tier::ReadOnly => true,
            Tier::WorkspaceWrite => matches!(
                self.mode,
                ApprovalMode::Default | ApprovalMode::AcceptEdits | ApprovalMode::BypassSafe
            ),
            Tier::PromptWrite | Tier::ShellControl => self.mode == ApprovalMode::BypassSafe,
            Tier::DestructiveAdmin => false,
        };

        PermissionDecision {
            granted: auto,
            requires_prompt: !auto,
            tier,
            reason: if auto {
                "auto-approved by tier/mode".to_owned()
            } else {
                format!("tier {} requires user approval", u8::from(tier))
            },
        }
    }

    /// Evaluates a tool call with policy override resolution, write-root escalation, and
    /// per-sub-operation gating for `batch_operations`.
    #[allow(clippy::too_many_arguments)]
    pub fn check_tool_with_context(
        &self,
        tool_name: &str,
        canonical_name: Option<&str>,
        fallback_tier: Tier,
        command_arg: Option<&str>,
        is_write: bool,
        target_paths: &[&Path],
        batch_ops: &[(&str, Option<&Path>)],
    ) -> PermissionDecision {
        let (mut effective_tier, _) = self.resolve_tier(tool_name, canonical_name, fallback_tier);

        if is_write
            && !self.write_roots.is_empty()
            && target_paths.iter().any(|p| !self.is_within_write_roots(p))
        {
            effective_tier = escalate_tier(effective_tier);
        }

        for (sub_op, sub_path) in batch_ops {
            let sub_tool = match sub_op.to_ascii_lowercase().as_str() {
                "write" | "write_file" => "fs.write_file",
                "create_file" => "fs.create_file",
                "create_dir" | "create_directory" => "fs.create_directory",
                "append" | "append_file" => "fs.append_file",
                "copy" => "fs.copy",
                "move" => "fs.move",
                "rename" => "fs.rename",
                "trash" => "fs.trash",
                "delete" => "fs.delete",
                _ => "unknown_batch_op",
            };
            let (mut sub_tier, _) = self.resolve_tier(sub_tool, None, Tier::ShellControl);
            if let Some(p) = sub_path
                && !self.write_roots.is_empty()
                && !self.is_within_write_roots(p)
            {
                sub_tier = escalate_tier(sub_tier);
            }
            let sub_dec = self.check(sub_tool, sub_tier, None);
            if !sub_dec.granted {
                return PermissionDecision {
                    granted: false,
                    requires_prompt: sub_dec.requires_prompt,
                    tier: sub_dec.tier,
                    reason: format!("batch sub-operation '{sub_op}' denied: {}", sub_dec.reason),
                };
            }
            if sub_dec.tier > effective_tier {
                effective_tier = sub_dec.tier;
            }
        }

        self.check(tool_name, effective_tier, command_arg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deny_overrides_allow_and_admin_never_auto_approved() {
        let mut gate = PermissionGate::new(&PolicyOptions {
            allow: vec!["fs_*".to_owned()],
            deny: vec!["fs_trash".to_owned()],
            command_prefix_allowlist: vec!["git status".to_owned()],
            mode: ApprovalMode::Default,
            ..Default::default()
        });
        gate.grant_session("*");

        assert!(!gate.check("fs_trash", Tier::PromptWrite, None).granted);
        assert!(gate.check("fs_read_file", Tier::ReadOnly, None).granted);
        let admin = gate.check("admin_service_restart", Tier::DestructiveAdmin, None);
        assert!(!admin.granted);
        assert!(admin.requires_prompt);
    }

    #[test]
    fn pause_all_blocks_even_tier0() {
        let mut gate = PermissionGate::new(&PolicyOptions::default());
        gate.set_pause_all(true, Some("emergency".to_owned()));
        let d = gate.check("echo", Tier::ReadOnly, None);
        assert!(!d.granted);
        assert!(!d.requires_prompt);
    }

    #[test]
    fn privacy_gate_detects_env_and_secrets() {
        let pg = PrivacyGate::new(
            &["**/.env*".to_owned()],
            &["(?:ghp_[0-9a-zA-Z]{36})".to_owned()],
            true,
        );
        assert!(pg.is_ok());
        if let Ok(gate) = pg {
            assert!(gate.is_local_only_path(".env"));
            assert!(!gate.is_local_only_path("src/main.rs"));
            assert_eq!(
                gate.detect_secrets("tok=ghp_1234567890abcdef1234567890abcdef1234")
                    .len(),
                1
            );
        }
    }
}
