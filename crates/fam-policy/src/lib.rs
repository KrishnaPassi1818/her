//! 5-tier permission gate, approval modes, privacy gate, taint tracking, and secrets (`R-P3-03`, `R-P3-06`).

pub mod privacy;
pub mod secrets;

use fam_types::Tier;
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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
}

pub struct PermissionGate {
    allow_globs: GlobSet,
    deny_globs: GlobSet,
    command_prefixes: Vec<String>,
    mode: ApprovalMode,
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

impl PermissionGate {
    pub fn new(opts: &PolicyOptions) -> Self {
        Self {
            allow_globs: compile_globs(&opts.allow),
            deny_globs: compile_globs(&opts.deny),
            command_prefixes: opts.command_prefix_allowlist.clone(),
            mode: opts.mode,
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

    pub fn check(
        &self,
        tool_name: &str,
        tier: Tier,
        command_arg: Option<&str>,
    ) -> PermissionDecision {
        // 0. Global kill switch (pause_all / fam panic)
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

        // 5. Tier 3 command prefix allowlist
        if tier == Tier::ShellControl
            && let Some(cmd) = command_arg
        {
            let trimmed = cmd.trim();
            if self.command_prefixes.iter().any(|p| trimmed.starts_with(p)) {
                return PermissionDecision {
                    granted: true,
                    requires_prompt: false,
                    tier,
                    reason: "command matched prefix allowlist".to_owned(),
                };
            }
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
