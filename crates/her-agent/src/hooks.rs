//! Lifecycle hooks, project instructions (`HER.md`/`AANYA.md`/`FAM.md`/`AGENTS.md`), and custom slash commands (`R-P6-04`).

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    SessionStart,
    UserPromptSubmit,
    PreToolUse,
    PostToolUse,
    Stop,
}

pub type HookCallback = Box<dyn Fn(HookEvent, &str) -> Result<(), String> + Send + Sync>;

#[derive(Default)]
pub struct HookManager {
    hooks: Vec<(HookEvent, HookCallback)>,
}

impl HookManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, event: HookEvent, cb: HookCallback) {
        self.hooks.push((event, cb));
    }

    pub fn trigger(&self, event: HookEvent, payload: &str) -> Result<(), String> {
        for (ev, cb) in &self.hooks {
            if *ev == event {
                cb(event, payload)?;
            }
        }
        Ok(())
    }
}

/// Loads `HER.md`, legacy `AANYA.md`/`FAM.md`, or `AGENTS.md` from `workspace_root` if present.
pub fn load_project_instructions(workspace_root: &Path) -> Option<String> {
    for name in ["HER.md", "AANYA.md", "FAM.md", "AGENTS.md"] {
        let p = workspace_root.join(name);
        if p.is_file()
            && let Ok(text) = std::fs::read_to_string(p)
        {
            return Some(text);
        }
    }
    None
}

/// Expands `.her/commands/<cmd>.md` (or legacy `.aanya/commands/<cmd>.md`) replacing `$ARGUMENTS` with `args`.
pub fn expand_slash_command(workspace_root: &Path, cmd_name: &str, args: &str) -> Option<String> {
    let clean = cmd_name.trim_start_matches('/');
    if clean.contains('/') || clean.contains('\\') || clean.contains("..") {
        return None;
    }
    let primary = workspace_root
        .join(".her/commands")
        .join(format!("{clean}.md"));
    let path = if primary.is_file() {
        primary
    } else {
        workspace_root
            .join(".aanya/commands")
            .join(format!("{clean}.md"))
    };
    let template = std::fs::read_to_string(path).ok()?;
    Some(template.replace("$ARGUMENTS", args))
}
