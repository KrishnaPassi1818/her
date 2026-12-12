//! `her` CLI entrypoint (`R-P7-02`, `R-P7-04`).

mod bench_ax;
mod bench_her;
mod mcp_bridge;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use her_agent::{AgentConfig, Session};
use her_config::{HerConfig, LoadConfigOptions, load_config, show_effective_json};
use her_desktop_core::register_all_desktop_tools;
use her_memory::{
    MemoryDatabase, ensure_all_migrated_dirs, legacy_directory_pairs, migrate_all_legacy_dirs,
    migrate_legacy_home,
};
use her_policy::{ApprovalMode, PolicyOptions, collect_write_roots};
use her_provider::ollama::{OllamaConfig, OllamaProvider};
use her_sandbox_core::{WorkspaceRoot, bwrap_available, bwrap_usable};
use her_session::CheckpointManager;
use her_tools::ToolRegistry;
use her_tools_code::TestRunTool;
use her_tools_db::SqlQueryTool;
use her_tools_email::{EmailBackend, FixtureMailboxBackend, register_email_tools};
use her_tools_fs::{
    CreateDirTool, DeleteFileTool, EditFileTool, FileInfoTool, FsUndoTool, GlobTool, ListDirTool,
    MoveFileTool, ReadFileTool, WriteFileTool,
};
use her_tools_git::GitTool;
use her_tools_office::DocxReadTool;
use her_tools_search::GrepTool;
use her_tools_shell::RunCommandTool;
use her_tools_web::HttpRequestTool;
use her_trace::{JsonlTracer, TraceDetails, TraceEventType, read_trace, redact_secrets};
use her_types::{AgentEvent, RunId, SessionCommand, SessionId};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
    StreamJson,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum CliApprovalMode {
    Default,
    AcceptEdits,
    Plan,
    BypassSafe,
}

impl CliApprovalMode {
    const fn as_cli_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::AcceptEdits => "accept-edits",
            Self::Plan => "plan",
            Self::BypassSafe => "bypass-safe",
        }
    }
}

impl From<CliApprovalMode> for ApprovalMode {
    fn from(m: CliApprovalMode) -> Self {
        match m {
            CliApprovalMode::Default => Self::Default,
            CliApprovalMode::AcceptEdits => Self::AcceptEdits,
            CliApprovalMode::Plan => Self::Plan,
            CliApprovalMode::BypassSafe => Self::BypassSafe,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verbosity {
    Quiet,
    Normal,
    Verbose,
    Debug,
}

#[derive(Parser)]
#[command(
    name = "her",
    version,
    about = "her: local-first Rust AI agent harness"
)]
struct Cli {
    /// Optional positional prompt for one-shot headless execution
    #[arg(value_name = "PROMPT")]
    prompt: Option<String>,

    /// Headless one-shot prompt mode
    #[arg(short = 'p', long = "print")]
    print_prompt: Option<String>,

    /// Output format for headless mode
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    output_format: OutputFormat,

    /// Quiet output: final answer and critical errors only
    #[arg(short = 'q', long, conflicts_with_all = ["verbose", "debug"])]
    quiet: bool,

    /// Verbose output: detailed tool selection, redacted args, timing, and verification
    #[arg(short = 'v', long)]
    verbose: bool,

    /// Debug output: developer diagnostics, internal event IDs, and sanitized protocol details
    #[arg(long)]
    debug: bool,

    /// Suppress non-security trace logging for sensitive sessions
    #[arg(long, global = true)]
    no_log: bool,

    /// Model reference override (e.g. ollama:qwen3.5:4b)
    #[arg(long, global = true)]
    model: Option<String>,

    /// Role override (assistant, coder, router)
    #[arg(long, global = true)]
    role: Option<String>,

    /// Enforce local-only execution (disables cloud providers)
    #[arg(long, global = true)]
    local_only: bool,

    /// Override Ollama base URL
    #[arg(long, global = true)]
    ollama_url: Option<String>,

    /// Tool approval mode (default, accept-edits, plan, bypass-safe)
    #[arg(long, global = true, value_enum, default_value_t = CliApprovalMode::Default)]
    approval_mode: CliApprovalMode,

    #[command(subcommand)]
    cmd: Option<SubCmd>,
}

#[derive(Subcommand)]
enum SubCmd {
    /// Inspect local environment, Ollama, GPU, sandbox, and tools
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Config inspection
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Trace inspection & replay
    Trace {
        #[command(subcommand)]
        action: TraceAction,
    },
    /// Migrate legacy ~/.aanya / ~/.fam and XDG aanya directories safely to HER
    Migrate {
        #[arg(long)]
        from: Option<PathBuf>,
        #[arg(long)]
        to: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Engage or clear the global pause_all kill switch
    Panic {
        #[arg(long)]
        resume: bool,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Memory DB inspection
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },
    /// Inspect registered tools and their risk tiers
    Tools {
        #[command(subcommand)]
        action: ToolsAction,
    },
    /// Run benchmark suites
    Bench {
        #[command(subcommand)]
        action: BenchAction,
    },
    /// Run AX live local-model evaluations against the deterministic fixture suite
    BenchAx(bench_ax::BenchAxArgs),
    /// Generate shell completion script for bash, zsh, or fish
    Completions {
        #[arg(value_enum)]
        shell: CompletionShell,
    },
    /// Run layered test suites (wraps scripts/run-all-tests.sh)
    Test {
        #[arg(long, default_value = "all")]
        layer: String,
        #[arg(long)]
        live_desktop: bool,
        #[arg(long)]
        live_anarc: bool,
    },
    /// Internal NDJSON stdio backend for `her-tui`
    #[command(name = "tui-backend", hide = true)]
    TuiBackend,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum, Debug)]
enum CompletionShell {
    Bash,
    Zsh,
    Fish,
}

fn render_shell_completion(shell: CompletionShell) -> &'static str {
    match shell {
        CompletionShell::Bash => concat!(
            "_her() {\n",
            "    local cur=\"${COMP_WORDS[COMP_CWORD]}\"\n",
            "    if [ \"$COMP_CWORD\" -eq 1 ]; then\n",
            "        COMPREPLY=( $(compgen -W \"doctor tools bench bench-ax test config trace memory checkpoint replay panic resume migrate tui completions -p --print --quiet --verbose --debug --no-log --model --ollama-url --output-format --approve-mode --role --workspace --help --version\" -- \"$cur\") )\n",
            "    fi\n",
            "}\n",
            "complete -F _her her\n"
        ),
        CompletionShell::Zsh => concat!(
            "#compdef her\n",
            "_arguments '*:command:(doctor tools bench bench-ax test config trace memory checkpoint replay panic resume migrate tui completions)'\n"
        ),
        CompletionShell::Fish => concat!(
            "complete -c her -f\n",
            "for cmd in doctor tools bench bench-ax test config trace memory checkpoint replay panic resume migrate tui completions\n",
            "    complete -c her -n \"__fish_use_subcommand\" -a \"$cmd\"\n",
            "end\n",
            "complete -c her -s p -l print -d 'Headless non-interactive print mode'\n",
            "complete -c her -s q -l quiet -d 'Final response only'\n",
            "complete -c her -s v -l verbose -d 'Compact live step summaries'\n",
            "complete -c her -l debug -d 'Detailed tool/permission diagnostics'\n",
            "complete -c her -l no-log -d 'Disable non-security trace persistence'\n"
        ),
    }
}

#[derive(Subcommand)]
enum ToolsAction {
    List {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum BenchAction {
    Run(bench_her::BenchRunArgs),
}

#[derive(Subcommand)]
enum ConfigAction {
    Show {
        #[arg(long)]
        effective: bool,
    },
}

#[derive(Subcommand)]
enum TraceAction {
    Replay { file: PathBuf },
    Stats { file: PathBuf },
}

#[derive(Subcommand)]
enum MemoryAction {
    List {
        #[arg(long)]
        db: PathBuf,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    Search {
        #[arg(long)]
        db: PathBuf,
        query: String,
    },
}

#[derive(Serialize)]
struct DoctorCheck {
    component: &'static str,
    ok: bool,
    detail: String,
}

fn check_bin(name: &str, arg: &str) -> (bool, String) {
    match Command::new(name).arg(arg).output() {
        Ok(out) if out.status.success() => {
            let first = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("ok")
                .trim()
                .to_owned();
            (true, first)
        }
        _ => (false, "not found".to_owned()),
    }
}

fn default_global_config_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".her"))
}

fn xdg_env_paths() -> (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) {
    (
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from),
    )
}

pub(crate) fn find_repo_root() -> Result<PathBuf> {
    let mut cur = std::env::current_dir()?;
    loop {
        if cur.join("benchmarks/v3/tasks").is_dir() && cur.join("config").is_dir() {
            return Ok(cur);
        }
        if !cur.pop() {
            break;
        }
    }
    Ok(std::env::current_dir()?)
}

fn load_effective_config(
    cli_default_model: Option<String>,
    cli_default_role: Option<String>,
) -> anyhow::Result<HerConfig> {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        let (xdg_cfg, xdg_data, xdg_cache) = xdg_env_paths();
        let _ = ensure_all_migrated_dirs(
            &home,
            xdg_cfg.as_deref(),
            xdg_data.as_deref(),
            xdg_cache.as_deref(),
        );
    }
    let cwd = std::env::current_dir()?;
    let project_dir = if cwd.join(".her").is_dir() {
        cwd.join(".her")
    } else if cwd.join(".aanya").is_dir() {
        cwd.join(".aanya")
    } else if cwd.join(".fam").is_dir() {
        cwd.join(".fam")
    } else {
        cwd.join(".her")
    };
    let global_dir = default_global_config_dir()
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(|d| PathBuf::from(d).join("her")));
    Ok(load_config(&LoadConfigOptions {
        defaults_dir: Some(cwd.join("config")),
        global_dir,
        project_dir: Some(project_dir),
        cli_default_model,
        cli_default_role,
        ..Default::default()
    })?)
}

fn build_tool_registry(
    workspace_root: &Path,
    cfg: Option<&HerConfig>,
    checkpoints: Option<Arc<std::sync::Mutex<CheckpointManager>>>,
) -> Result<ToolRegistry> {
    let root = Arc::new(WorkspaceRoot::open(workspace_root)?);
    let mut reg = ToolRegistry::new();
    reg.register(Arc::new(ReadFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(WriteFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(EditFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(GlobTool::new(Arc::clone(&root))));
    reg.register(Arc::new(ListDirTool::new(Arc::clone(&root))));
    reg.register(Arc::new(FileInfoTool::new(Arc::clone(&root))));
    reg.register(Arc::new(MoveFileTool::new(Arc::clone(&root))));
    reg.register(Arc::new(CreateDirTool::new(Arc::clone(&root))));
    reg.register(Arc::new(DeleteFileTool::new(Arc::clone(&root))));
    if let Some(cp) = checkpoints {
        reg.register(Arc::new(FsUndoTool::new(cp)));
    }
    reg.register(Arc::new(GrepTool::new(Arc::clone(&root))));
    reg.register(Arc::new(RunCommandTool::new(Arc::clone(&root))));
    reg.register(Arc::new(GitTool::new(Arc::clone(&root))));
    reg.register(Arc::new(TestRunTool::new(Arc::clone(&root))));
    reg.register(Arc::new(HttpRequestTool::new(Vec::new())));
    reg.register(Arc::new(SqlQueryTool::new(Arc::clone(&root))));
    reg.register(Arc::new(DocxReadTool::new(Arc::clone(&root))));
    her_browser::register_webdriver_browser_tools(&mut reg, root);
    let email_backend: Arc<dyn EmailBackend> = match std::env::var("HER_EMAIL_FIXTURE")
        .or_else(|_| std::env::var("AANYA_EMAIL_FIXTURE"))
        .or_else(|_| std::env::var("FAM_EMAIL_FIXTURE"))
    {
        Ok(path) if !path.trim().is_empty() => {
            Arc::new(FixtureMailboxBackend::open_json_file(Path::new(&path))?)
        }
        _ => Arc::new(FixtureMailboxBackend::new(Vec::new(), Vec::new())),
    };
    register_email_tools(&mut reg, email_backend);
    let platform: Arc<dyn her_platform::PlatformBackend> =
        Arc::from(her_platform::default_backend());
    let (deny_apps, deny_wins) = cfg.map_or_else(
        || (Vec::new(), Vec::new()),
        |c| {
            (
                c.system.denylist_apps.clone(),
                c.system.denylist_window_classes.clone(),
            )
        },
    );
    register_all_desktop_tools(&mut reg, &platform, None, deny_apps, deny_wins);
    Ok(reg)
}

async fn check_ollama(base_url: &str) -> (bool, String) {
    let url = format!("{}/api/tags", base_url.trim_end_matches('/'));
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
    {
        Ok(c) => c,
        Err(e) => return (false, format!("http client error: {e}")),
    };
    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                let count = json
                    .get("models")
                    .and_then(|m| m.as_array())
                    .map_or(0, Vec::len);
                (true, format!("connected at {base_url} ({count} models)"))
            } else {
                (true, format!("connected at {base_url}"))
            }
        }
        Ok(resp) => (
            false,
            format!("HTTP {} from {url} — check `ollama serve`", resp.status()),
        ),
        Err(e) => (
            false,
            format!("unreachable at {base_url} ({e}) — start with `ollama serve`"),
        ),
    }
}

async fn run_doctor(json_out: bool, ollama_url: Option<String>) -> Result<()> {
    let (git_ok, git_det) = check_bin("git", "--version");
    let (soffice_ok, soffice_det) = check_bin("soffice", "--version");
    let bwrap_ok = bwrap_available();
    let bwrap_exec_ok = bwrap_usable();
    let cfg_res = load_effective_config(None, None);
    let (cfg_ok, cfg_det, anarc_cmd) = match cfg_res {
        Ok(ref cfg) => {
            let cmd = cfg
                .servers
                .servers
                .get("browser")
                .and_then(|s| s.command.clone());
            (
                true,
                format!(
                    "loaded (default_model={}, {} model profiles)",
                    cfg.general.default_model,
                    cfg.models.models.len()
                ),
                cmd,
            )
        }
        Err(ref e) => (false, format!("config error: {e}"), None),
    };
    let ollama_base = ollama_url
        .or_else(|| std::env::var("OLLAMA_HOST").ok())
        .unwrap_or_else(|| "http://127.0.0.1:11434".to_owned());
    let (ollama_ok, ollama_det) = check_ollama(&ollama_base).await;
    let (anarc_ok, anarc_det) = match her_browser::resolve_anarc_command(anarc_cmd.as_deref()) {
        Some(cmd) => {
            if Path::new(&cmd).exists() {
                if cmd.ends_with("anarc-ctl") {
                    check_bin(&cmd, "version")
                } else {
                    check_bin(&cmd, "--version")
                }
            } else {
                (false, format!("configured binary not found: {cmd}"))
            }
        }
        None => (
            false,
            "anarc-ctl not found via HER_ANARC_CTL, servers.toml, or PATH".to_owned(),
        ),
    };

    let detected_browsers = her_browser::detect_browsers();
    let wd_browsers: Vec<String> = detected_browsers
        .iter()
        .filter(|b| b.kind != her_browser::BrowserKind::Anarc)
        .map(|b| {
            format!(
                "{}({}{})",
                b.kind.as_str(),
                b.executable,
                if b.webdriver.is_some() {
                    "+driver"
                } else {
                    ",no-driver"
                }
            )
        })
        .collect();
    let (wd_ok, wd_det) = if wd_browsers.is_empty() {
        (
            false,
            "no Chrome/Chromium/Brave WebDriver target detected".to_owned(),
        )
    } else {
        (true, wd_browsers.join(", "))
    };
    let desktop_compositor = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "wayland".to_owned()
        } else if std::env::var_os("DISPLAY").is_some() {
            "x11".to_owned()
        } else {
            "headless".to_owned()
        }
    });
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".to_owned());
    let helper_bins = [
        "hyprctl",
        "wtype",
        "ydotool",
        "grim",
        "wl-copy",
        "wl-paste",
        "notify-send",
        "xdotool",
    ];
    let mut missing_helpers = Vec::new();
    for bin in helper_bins {
        if !Command::new("which")
            .arg(bin)
            .output()
            .is_ok_and(|o| o.status.success())
        {
            missing_helpers.push(bin);
        }
    }
    let desktop_detail = if missing_helpers.is_empty() {
        format!("session={session_type}, compositor={desktop_compositor} (all helpers installed)")
    } else {
        format!(
            "session={session_type}, compositor={desktop_compositor}; missing optional helpers: {} (Arch: sudo pacman -S wtype ydotool grim wl-clipboard libnotify xdotool)",
            missing_helpers.join(", ")
        )
    };

    let (fixture_ok, fixture_det) = match her_eval::spawn_fixture_server().await {
        Ok((addr, _state, handle)) => {
            let url = format!("http://{addr}");
            let ok = reqwest::Client::new()
                .get(format!("{url}/"))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success());
            handle.abort();
            (
                ok,
                if ok {
                    format!("smoke OK ({url}/)")
                } else {
                    format!("smoke HTTP error ({url}/)")
                },
            )
        }
        Err(e) => (false, format!("spawn failed: {e}")),
    };
    let terminal_candidates = [
        "xterm",
        "foot",
        "kitty",
        "alacritty",
        "ghostty",
        "wezterm",
        "konsole",
        "gnome-terminal",
    ];
    let found_terms: Vec<&str> = terminal_candidates
        .iter()
        .copied()
        .filter(|b| check_bin(b, "--version").0 || check_bin(b, "-version").0)
        .collect();
    let (term_ok, term_det) = if found_terms.is_empty() {
        (
            false,
            "dry check: no terminal emulator found on PATH".to_owned(),
        )
    } else {
        (
            true,
            format!("dry check ready ({})", found_terms.join(", ")),
        )
    };

    let checks = vec![
        DoctorCheck {
            component: "OS",
            ok: true,
            detail: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
        },
        DoctorCheck {
            component: "Desktop",
            ok: std::env::var_os("WAYLAND_DISPLAY").is_some()
                || std::env::var_os("DISPLAY").is_some(),
            detail: desktop_detail,
        },
        DoctorCheck {
            component: "Config",
            ok: cfg_ok,
            detail: cfg_det,
        },
        DoctorCheck {
            component: "DataDirs",
            ok: true,
            detail: {
                let target = default_global_config_dir()
                    .map_or_else(|| "~/.her".to_owned(), |p| p.display().to_string());
                let pending_legacy: Vec<String> = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| {
                        let (xdg_cfg, xdg_data, xdg_cache) = xdg_env_paths();
                        legacy_directory_pairs(
                            &home,
                            xdg_cfg.as_deref(),
                            xdg_data.as_deref(),
                            xdg_cache.as_deref(),
                        )
                        .into_iter()
                        .filter(|(_, from, to)| {
                            from.is_dir() && !to.join(".migrated-from-legacy").exists()
                        })
                        .map(|(label, from, _)| format!("{label} ({})", from.display()))
                        .collect()
                    })
                    .unwrap_or_default();
                if pending_legacy.is_empty() {
                    format!("active={target} (no pending legacy migrations)")
                } else {
                    format!(
                        "active={target}; pending legacy dirs: {}",
                        pending_legacy.join(", ")
                    )
                }
            },
        },
        DoctorCheck {
            component: "Ollama",
            ok: ollama_ok,
            detail: ollama_det,
        },
        DoctorCheck {
            component: "Git",
            ok: git_ok,
            detail: git_det,
        },
        DoctorCheck {
            component: "LibreOffice",
            ok: soffice_ok,
            detail: soffice_det,
        },
        DoctorCheck {
            component: "Bubblewrap",
            ok: bwrap_ok,
            detail: if bwrap_exec_ok {
                "available (sandbox_mode=bwrap active)".to_owned()
            } else if bwrap_ok {
                "installed, userns restricted (sandbox_mode=unconfined)".to_owned()
            } else {
                "not installed (sandbox_mode=unconfined)".to_owned()
            },
        },
        DoctorCheck {
            component: "ANARC",
            ok: anarc_ok,
            detail: anarc_det,
        },
        DoctorCheck {
            component: "WebDriver",
            ok: wd_ok,
            detail: wd_det,
        },
        DoctorCheck {
            component: "FixtureServer",
            ok: fixture_ok,
            detail: fixture_det,
        },
        DoctorCheck {
            component: "TerminalDryCheck",
            ok: term_ok,
            detail: term_det,
        },
    ];

    if json_out {
        println!("{}", serde_json::to_string_pretty(&checks)?);
    } else {
        for c in &checks {
            println!(
                "[{}] {}: {}",
                if c.ok { "PASS" } else { "WARN" },
                c.component,
                c.detail
            );
        }
    }
    Ok(())
}

fn default_panic_lock_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(home).join(".her/panic.lock")
}

const TUI_HELP_TEXT: &str = "\
Available commands:
  /help           Show this help message
  /clear          Clear conversation history
  /undo, /rewind  Undo filesystem mutations from the last turn
  /exit, /quit    Exit her

Keys:
  Enter           Send prompt
  Up / Down       Navigate input history
  PageUp / Down   Scroll conversation
  Esc             Interrupt current response
  Ctrl+C          Quit";

#[allow(clippy::too_many_arguments)]
async fn init_session_runtime(
    initial_prompt: Option<&str>,
    interactive_approval: bool,
    no_log: bool,
    model: Option<String>,
    role: Option<String>,
    ollama_url: Option<String>,
    approval_mode: CliApprovalMode,
) -> Result<(Session, Option<JsonlTracer>, RunId)> {
    let loaded_cfg = load_effective_config(model.clone(), role.clone())?;
    let provider = OllamaProvider::new(OllamaConfig {
        base_url: ollama_url
            .or_else(|| std::env::var("OLLAMA_HOST").ok())
            .unwrap_or_else(|| "http://127.0.0.1:11434".to_owned()),
        ..Default::default()
    })?;
    let raw_model = loaded_cfg
        .general
        .default_model
        .strip_prefix("ollama:")
        .unwrap_or(&loaded_cfg.general.default_model)
        .to_owned();
    let cwd = std::env::current_dir()?;
    let checkpoints = Arc::new(std::sync::Mutex::new(CheckpointManager::new()));
    let mut cfg = AgentConfig {
        model: raw_model,
        role: loaded_cfg.general.default_role.clone(),
        max_steps: usize::try_from(loaded_cfg.general.max_steps).unwrap_or(30),
        workspace_root: Some(cwd.clone()),
        shared_checkpoints: Some(Arc::clone(&checkpoints)),
        interactive_approval,
        ..Default::default()
    };
    if let Some(m) = model {
        cfg.model = m.strip_prefix("ollama:").unwrap_or(&m).to_owned();
    }
    if let Some(r) = role {
        cfg.role = r;
    }
    let full_model_key =
        if cfg.model.contains(':') && loaded_cfg.models.models.contains_key(&cfg.model) {
            cfg.model.clone()
        } else {
            format!("ollama:{}", cfg.model)
        };
    if let Some(mc) = loaded_cfg
        .models
        .models
        .get(&full_model_key)
        .or_else(|| loaded_cfg.models.models.get(&cfg.model))
    {
        cfg.max_ctx = mc.num_ctx;
    }

    let policy = PolicyOptions {
        allow: loaded_cfg.policy.allow.clone(),
        deny: loaded_cfg.policy.deny.clone(),
        command_prefix_allowlist: loaded_cfg.policy.command_prefix_allowlist.clone(),
        mode: approval_mode.into(),
        tool_tier_overrides: loaded_cfg.policy.tool_tier_overrides.clone(),
        write_roots: collect_write_roots(Some(&cwd)),
        strict_unknown_tools: true,
    };
    let panic_lock = default_panic_lock_path();
    let pause_reason = if panic_lock.exists() {
        Some(
            std::fs::read_to_string(&panic_lock)
                .unwrap_or_else(|_| "panic.lock engaged".to_owned()),
        )
    } else {
        None
    };

    let mut registry = build_tool_registry(&cwd, Some(&loaded_cfg), Some(checkpoints))?;
    mcp_bridge::attach_mcp_servers(&loaded_cfg, &mut registry).await;

    let run_stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let session_id = SessionId::from(format!("sess_{run_stamp}"));
    let run_id = RunId::from(format!("run_{run_stamp}"));
    let trace_dir = default_global_config_dir()
        .unwrap_or_else(|| cwd.join(".her"))
        .join("traces");
    let mut tracer = JsonlTracer::with_options(&trace_dir, session_id, run_id.clone(), no_log).ok();
    if let Some(t) = tracer.as_mut() {
        let mut d = BTreeMap::new();
        if let Some(prompt) = initial_prompt {
            d.insert(
                "prompt".to_owned(),
                serde_json::json!(redact_secrets(prompt)),
            );
        }
        let _ = t.emit_detailed(
            TraceEventType::SessionStart,
            TraceDetails {
                correlation_id: Some(run_id.as_str().to_owned()),
                status: Some("started".to_owned()),
                ..Default::default()
            },
            d,
        );
    }

    let session = Session::spawn_with_policy(
        Arc::new(provider),
        Arc::new(registry),
        cfg,
        &policy,
        pause_reason,
    );
    Ok((session, tracer, run_id))
}

fn record_session_trace_event(
    tracer: Option<&mut JsonlTracer>,
    run_id: &RunId,
    step_idx: &mut u64,
    tool_names_by_id: &mut BTreeMap<String, String>,
    ev: &AgentEvent,
) {
    let Some(t) = tracer else {
        return;
    };
    match ev {
        AgentEvent::ToolCall { id, name, args } => {
            *step_idx += 1;
            tool_names_by_id.insert(id.as_str().to_owned(), name.clone());
            let mut d = BTreeMap::new();
            d.insert("args".to_owned(), serde_json::json!(args));
            let _ = t.emit_detailed(
                TraceEventType::ToolCall,
                TraceDetails {
                    step_id: Some(*step_idx),
                    tool_name: Some(name.clone()),
                    status: Some("started".to_owned()),
                    correlation_id: Some(id.as_str().to_owned()),
                    ..Default::default()
                },
                d,
            );
        }
        AgentEvent::ToolResult {
            call_id,
            is_error,
            content,
            duration_ms,
        } => {
            let tname = tool_names_by_id
                .get(call_id.as_str())
                .cloned()
                .unwrap_or_else(|| "tool".to_owned());
            let status_str = if *is_error { "error" } else { "ok" };
            let ev_kind = if content.contains("PermissionDenied") {
                TraceEventType::Permission
            } else {
                TraceEventType::ToolResult
            };
            let mut d = BTreeMap::new();
            d.insert(
                "preview".to_owned(),
                serde_json::json!(redact_secrets(
                    content.chars().take(240).collect::<String>().as_str()
                )),
            );
            let _ = t.emit_detailed(
                ev_kind,
                TraceDetails {
                    step_id: Some(*step_idx),
                    tool_name: Some(tname),
                    duration_ms: *duration_ms,
                    status: Some(status_str.to_owned()),
                    correlation_id: Some(call_id.as_str().to_owned()),
                    ..Default::default()
                },
                d,
            );
        }
        AgentEvent::Finish { total_tokens, .. } => {
            let mut d = BTreeMap::new();
            d.insert("totalTokens".to_owned(), serde_json::json!(total_tokens));
            let _ = t.emit_detailed(
                TraceEventType::SessionEnd,
                TraceDetails {
                    status: Some("done".to_owned()),
                    correlation_id: Some(run_id.as_str().to_owned()),
                    ..Default::default()
                },
                d,
            );
        }
        AgentEvent::Error { message } => {
            let mut d = BTreeMap::new();
            d.insert(
                "error".to_owned(),
                serde_json::json!(redact_secrets(message)),
            );
            let _ = t.emit_detailed(
                TraceEventType::Error,
                TraceDetails {
                    status: Some("error".to_owned()),
                    correlation_id: Some(run_id.as_str().to_owned()),
                    ..Default::default()
                },
                d,
            );
        }
        _ => {}
    }
}

fn write_tui_event(out: &mut impl std::io::Write, ev: &AgentEvent) -> Result<()> {
    writeln!(out, "{}", serde_json::to_string(ev)?)?;
    out.flush()?;
    Ok(())
}

async fn run_tui_backend(
    no_log: bool,
    model: Option<String>,
    role: Option<String>,
    ollama_url: Option<String>,
    approval_mode: CliApprovalMode,
) -> Result<()> {
    use std::io::{BufRead, Write};

    let (mut session, mut tracer, run_id) =
        init_session_runtime(None, true, no_log, model, role, ollama_url, approval_mode).await?;

    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::channel::<SessionCommand>(32);
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(cmd) = serde_json::from_str::<SessionCommand>(trimmed)
                && cmd_tx.blocking_send(cmd).is_err()
            {
                return;
            }
        }
        let _ = cmd_tx.blocking_send(SessionCommand::Exit);
    });

    let mut stdout = std::io::BufWriter::new(std::io::stdout());
    let mut msg_seq: u64 = 0;
    let mut step_idx: u64 = 0;
    let mut tool_names_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut stdin_closed = false;

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv(), if !stdin_closed => {
                match maybe_cmd {
                    None => {
                        stdin_closed = true;
                        let _ = session.send(SessionCommand::Exit).await;
                    }
                    Some(SessionCommand::UserInput { text }) => {
                        msg_seq += 1;
                        write_tui_event(
                            &mut stdout,
                            &AgentEvent::Message {
                                id: format!("user_{msg_seq}"),
                                role: "user".to_owned(),
                                content: text.clone(),
                                model: None,
                            },
                        )?;
                        let trimmed = text.trim();
                        if trimmed == "/help" {
                            write_tui_event(
                                &mut stdout,
                                &AgentEvent::Finish {
                                    response: TUI_HELP_TEXT.to_owned(),
                                    total_tokens: 0,
                                },
                            )?;
                        } else if trimmed == "/exit" || trimmed == "/quit" {
                            let _ = session.send(SessionCommand::Exit).await;
                        } else {
                            if let Some(t) = tracer.as_mut() {
                                let mut d = BTreeMap::new();
                                d.insert(
                                    "prompt".to_owned(),
                                    serde_json::json!(redact_secrets(&text)),
                                );
                                let _ = t.emit_detailed(
                                    TraceEventType::SessionStart,
                                    TraceDetails {
                                        correlation_id: Some(run_id.as_str().to_owned()),
                                        status: Some("turn_started".to_owned()),
                                        ..Default::default()
                                    },
                                    d,
                                );
                            }
                            let _ = session.send(SessionCommand::UserInput { text }).await;
                        }
                    }
                    Some(cmd) => {
                        let is_exit = matches!(cmd, SessionCommand::Exit);
                        let _ = session.send(cmd).await;
                        if is_exit {
                            stdin_closed = true;
                        }
                    }
                }
            }
            ev_opt = session.next_event() => {
                let Some(ev) = ev_opt else {
                    break;
                };
                record_session_trace_event(
                    tracer.as_mut(),
                    &run_id,
                    &mut step_idx,
                    &mut tool_names_by_id,
                    &ev,
                );
                write_tui_event(&mut stdout, &ev)?;
                if matches!(ev, AgentEvent::Exit) {
                    break;
                }
            }
        }
    }
    let _ = stdout.flush();
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
async fn run_headless(
    prompt: String,
    fmt: OutputFormat,
    verbosity: Verbosity,
    no_log: bool,
    model: Option<String>,
    role: Option<String>,
    ollama_url: Option<String>,
    approval_mode: CliApprovalMode,
) -> Result<()> {
    let (mut session, mut tracer, run_id) = init_session_runtime(
        Some(&prompt),
        false,
        no_log,
        model,
        role,
        ollama_url,
        approval_mode,
    )
    .await?;

    if fmt == OutputFormat::Text && verbosity != Verbosity::Quiet {
        println!("Goal: {}", redact_secrets(&prompt));
    }

    session
        .send(SessionCommand::UserInput { text: prompt })
        .await?;

    let mut step_idx: u64 = 0;
    let mut tool_names_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut had_tool_activity = false;
    let mut interrupted = false;

    loop {
        let ev_opt = tokio::select! {
            _ = tokio::signal::ctrl_c(), if !interrupted => {
                interrupted = true;
                if fmt == OutputFormat::Text {
                    eprintln!("[cancel] Interrupt received; cancelling active step...");
                }
                let _ = session.send(SessionCommand::Interrupt).await;
                continue;
            }
            ev = session.next_event() => ev,
        };
        let Some(ev) = ev_opt else {
            break;
        };

        match fmt {
            OutputFormat::StreamJson => println!("{}", serde_json::to_string(&ev)?),
            OutputFormat::Json => {
                if let AgentEvent::Finish {
                    response,
                    total_tokens,
                } = &ev
                {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "response": response,
                            "total_tokens": total_tokens
                        }))?
                    );
                    break;
                } else if let AgentEvent::Error { message } = &ev {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "error": redact_secrets(message)
                        }))?
                    );
                    break;
                }
            }
            OutputFormat::Text => match &ev {
                AgentEvent::Init { model, role, .. } => {
                    if verbosity == Verbosity::Debug {
                        eprintln!(
                            "[debug] init model={model} role={role} run={}",
                            run_id.as_str()
                        );
                    }
                }
                AgentEvent::ToolCall { id, name, args } => {
                    step_idx += 1;
                    had_tool_activity = true;
                    tool_names_by_id.insert(id.as_str().to_owned(), name.clone());
                    if let Some(t) = tracer.as_mut() {
                        let mut d = BTreeMap::new();
                        d.insert("args".to_owned(), serde_json::json!(args));
                        let _ = t.emit_detailed(
                            TraceEventType::ToolCall,
                            TraceDetails {
                                step_id: Some(step_idx),
                                tool_name: Some(name.clone()),
                                status: Some("started".to_owned()),
                                correlation_id: Some(id.as_str().to_owned()),
                                ..Default::default()
                            },
                            d,
                        );
                    }
                    match verbosity {
                        Verbosity::Quiet => {}
                        Verbosity::Normal => println!("[tool] {name}"),
                        Verbosity::Verbose => {
                            let safe_args = redact_secrets(&serde_json::to_string(args)?);
                            println!("[tool] {name} args={safe_args}");
                        }
                        Verbosity::Debug => {
                            let safe_args = redact_secrets(&serde_json::to_string(args)?);
                            println!(
                                "[debug][step={step_idx} id={}] [tool] {name} args={safe_args}",
                                id.as_str()
                            );
                        }
                    }
                }
                AgentEvent::ToolResult {
                    call_id,
                    is_error,
                    content,
                    duration_ms,
                } => {
                    let tname = tool_names_by_id
                        .get(call_id.as_str())
                        .cloned()
                        .unwrap_or_else(|| "tool".to_owned());
                    let status_str = if *is_error { "error" } else { "ok" };
                    if let Some(t) = tracer.as_mut() {
                        let ev_kind = if content.contains("PermissionDenied") {
                            TraceEventType::Permission
                        } else {
                            TraceEventType::ToolResult
                        };
                        let mut d = BTreeMap::new();
                        d.insert(
                            "preview".to_owned(),
                            serde_json::json!(redact_secrets(
                                content.chars().take(240).collect::<String>().as_str()
                            )),
                        );
                        let _ = t.emit_detailed(
                            ev_kind,
                            TraceDetails {
                                step_id: Some(step_idx),
                                tool_name: Some(tname.clone()),
                                duration_ms: *duration_ms,
                                status: Some(status_str.to_owned()),
                                correlation_id: Some(call_id.as_str().to_owned()),
                                ..Default::default()
                            },
                            d,
                        );
                    }
                    let preview = redact_secrets(
                        &content
                            .lines()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .take(160)
                            .collect::<String>(),
                    );
                    match verbosity {
                        Verbosity::Quiet => {}
                        Verbosity::Normal => println!("[result] {tname} ({status_str}): {preview}"),
                        Verbosity::Verbose => println!(
                            "[result] {tname} ({status_str}, {}ms): {preview}",
                            duration_ms.unwrap_or(0)
                        ),
                        Verbosity::Debug => println!(
                            "[debug][id={}] [result] {tname} ({status_str}, {}ms): {preview}",
                            call_id.as_str(),
                            duration_ms.unwrap_or(0)
                        ),
                    }
                }
                AgentEvent::Finish {
                    response,
                    total_tokens,
                } => {
                    if let Some(t) = tracer.as_mut() {
                        let mut d = BTreeMap::new();
                        d.insert("totalTokens".to_owned(), serde_json::json!(total_tokens));
                        let _ = t.emit_detailed(
                            TraceEventType::SessionEnd,
                            TraceDetails {
                                status: Some("done".to_owned()),
                                correlation_id: Some(run_id.as_str().to_owned()),
                                ..Default::default()
                            },
                            d,
                        );
                    }
                    if verbosity == Verbosity::Quiet || !had_tool_activity {
                        println!("{response}");
                    } else if verbosity == Verbosity::Debug {
                        println!("[done][tokens={total_tokens}] {response}");
                    } else {
                        println!("[done] {response}");
                    }
                    break;
                }
                AgentEvent::Error { message } => {
                    let safe_msg = redact_secrets(message);
                    if let Some(t) = tracer.as_mut() {
                        let mut d = BTreeMap::new();
                        d.insert("error".to_owned(), serde_json::json!(safe_msg));
                        let _ = t.emit_detailed(
                            TraceEventType::Error,
                            TraceDetails {
                                status: Some("error".to_owned()),
                                correlation_id: Some(run_id.as_str().to_owned()),
                                ..Default::default()
                            },
                            d,
                        );
                    }
                    eprintln!("[error] {safe_msg}");
                    break;
                }
                AgentEvent::Warning { message } => {
                    if verbosity != Verbosity::Quiet {
                        eprintln!("[warn] {}", redact_secrets(message));
                    }
                }
                AgentEvent::Chunk { .. }
                | AgentEvent::ApprovalRequest { .. }
                | AgentEvent::Message { .. }
                | AgentEvent::Status { .. }
                | AgentEvent::Clear
                | AgentEvent::Exit => {}
            },
        }
        if matches!(
            ev,
            AgentEvent::Finish { .. } | AgentEvent::Error { .. } | AgentEvent::Exit
        ) {
            break;
        }
    }
    let _ = session.send(SessionCommand::Exit).await;
    Ok(())
}

fn find_sibling_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    None
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let verbosity = if cli.debug {
        Verbosity::Debug
    } else if cli.verbose {
        Verbosity::Verbose
    } else if cli.quiet {
        Verbosity::Quiet
    } else {
        Verbosity::Normal
    };

    if let Some(prompt) = cli.print_prompt.or(cli.prompt) {
        return run_headless(
            prompt,
            cli.output_format,
            verbosity,
            cli.no_log,
            cli.model,
            cli.role,
            cli.ollama_url,
            cli.approval_mode,
        )
        .await;
    }

    match cli.cmd {
        Some(SubCmd::Doctor { json }) => run_doctor(json, cli.ollama_url).await?,
        Some(SubCmd::Tools {
            action: ToolsAction::List { json },
        }) => {
            let loaded_cfg = load_effective_config(cli.model, cli.role)?;
            let cwd = std::env::current_dir()?;
            let mut reg = build_tool_registry(
                &cwd,
                Some(&loaded_cfg),
                Some(Arc::new(std::sync::Mutex::new(CheckpointManager::new()))),
            )?;
            mcp_bridge::attach_mcp_servers(&loaded_cfg, &mut reg).await;
            let mut specs = reg.specs();
            specs.sort_by(|a, b| a.name.cmp(&b.name));
            if json {
                println!("{}", serde_json::to_string_pretty(&specs)?);
            } else {
                for s in specs {
                    println!(
                        "{:<24} {:<24} T{}  {}",
                        s.name,
                        s.alias,
                        u8::from(s.tier),
                        s.description
                    );
                }
            }
        }
        Some(SubCmd::Bench {
            action: BenchAction::Run(args),
        }) => {
            let cfg = load_effective_config(cli.model, cli.role)?;
            bench_her::run_bench_entry(args, cfg).await?;
        }
        Some(SubCmd::BenchAx(args)) => {
            let cfg = load_effective_config(cli.model, cli.role)?;
            bench_ax::run_bench_ax(args, cfg).await?;
        }
        Some(SubCmd::Config {
            action: ConfigAction::Show { effective: _ },
        }) => {
            let cfg = load_effective_config(cli.model, cli.role)?;
            println!("{}", show_effective_json(&cfg)?);
        }
        Some(SubCmd::Trace { action }) => match action {
            TraceAction::Replay { file } => {
                for ev in read_trace(&file)? {
                    println!("[{:?}] {}", ev.event_type, serde_json::to_string(&ev.data)?);
                }
            }
            TraceAction::Stats { file } => {
                let evs = read_trace(&file)?;
                println!("{}", serde_json::json!({ "events": evs.len() }));
            }
        },
        Some(SubCmd::Migrate { from, to, dry_run }) => {
            if let (Some(src), Some(dst)) = (from, to) {
                let report = migrate_legacy_home(&src, &dst, dry_run)?;
                let validated_effective = if dry_run {
                    true
                } else {
                    load_config(&LoadConfigOptions {
                        defaults_dir: Some(std::env::current_dir()?.join("config")),
                        global_dir: Some(dst.clone()),
                        ..Default::default()
                    })
                    .is_ok()
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "report": report,
                        "validated_effective": validated_effective
                    }))?
                );
            } else {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .ok_or_else(|| anyhow::anyhow!("HOME environment variable is not set"))?;
                let (xdg_cfg, xdg_data, xdg_cache) = xdg_env_paths();
                let entries = migrate_all_legacy_dirs(
                    &home,
                    xdg_cfg.as_deref(),
                    xdg_data.as_deref(),
                    xdg_cache.as_deref(),
                    dry_run,
                )?;
                let validated_effective = if dry_run {
                    true
                } else {
                    load_effective_config(cli.model, cli.role).is_ok()
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "entries": entries,
                        "validated_effective": validated_effective
                    }))?
                );
            }
        }
        Some(SubCmd::Panic { resume, reason }) => {
            let lock = default_panic_lock_path();
            if resume {
                if lock.exists() {
                    std::fs::remove_file(&lock)?;
                }
                println!("Panic lock cleared.");
            } else {
                if let Some(parent) = lock.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&lock, reason.unwrap_or_else(|| "her panic".to_owned()))?;
                println!("PANIC engaged: {}", lock.display());
            }
        }
        Some(SubCmd::Memory { action }) => match action {
            MemoryAction::List { db, limit } => {
                let d = MemoryDatabase::open(&db)?;
                println!("{}", serde_json::to_string_pretty(&d.list_active(limit)?)?);
            }
            MemoryAction::Search { db, query } => {
                let d = MemoryDatabase::open(&db)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&d.search_text(&query, 20)?)?
                );
            }
        },
        Some(SubCmd::Completions { shell }) => {
            print!("{}", render_shell_completion(shell));
        }
        Some(SubCmd::Test {
            layer,
            live_desktop,
            live_anarc,
        }) => {
            let root = find_repo_root()?;
            let script = root.join("scripts/run-all-tests.sh");
            let mut cmd = std::process::Command::new("bash");
            cmd.arg(&script).arg("--layer").arg(&layer);
            if live_desktop {
                cmd.arg("--live-desktop");
            }
            if live_anarc {
                cmd.arg("--live-anarc");
            }
            let status = cmd.current_dir(&root).status()?;
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
        Some(SubCmd::TuiBackend) => {
            run_tui_backend(
                cli.no_log,
                cli.model,
                cli.role,
                cli.ollama_url,
                cli.approval_mode,
            )
            .await?;
        }
        None => {
            if let Some(tui_bin) = find_sibling_binary("her-tui") {
                let self_bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("her"));
                let mut cmd = Command::new(tui_bin);
                cmd.arg("--backend-bin").arg(self_bin);
                if let Some(m) = &cli.model {
                    cmd.arg("--model").arg(m);
                    cmd.arg("--backend-arg=--model")
                        .arg(format!("--backend-arg={m}"));
                }
                if let Some(r) = &cli.role {
                    cmd.arg("--role").arg(r);
                    cmd.arg("--backend-arg=--role")
                        .arg(format!("--backend-arg={r}"));
                }
                if let Some(url) = &cli.ollama_url {
                    cmd.arg("--backend-arg=--ollama-url")
                        .arg(format!("--backend-arg={url}"));
                }
                if cli.local_only {
                    cmd.arg("--backend-arg=--local-only");
                }
                if cli.no_log {
                    cmd.arg("--backend-arg=--no-log");
                }
                cmd.arg("--backend-arg=--approval-mode")
                    .arg(format!("--backend-arg={}", cli.approval_mode.as_cli_str()));
                cmd.arg("--backend-arg=tui-backend");
                let status = cmd.status()?;
                if !status.success() {
                    std::process::exit(status.code().unwrap_or(1));
                }
            } else {
                println!(
                    "her interactive TUI: pass '<prompt>' or -p '<prompt>' for headless mode, or --help for subcommands."
                );
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use her_policy::PermissionGate;

    #[tokio::test]
    async fn fs_read_file_is_tier_zero_and_allowed_in_default_mode() {
        let cfg_res = load_effective_config(None, None);
        assert!(cfg_res.is_ok());
        let reg_res = build_tool_registry(Path::new("."), cfg_res.as_ref().ok(), None);
        assert!(reg_res.is_ok());
        if let (Ok(cfg), Ok(mut reg)) = (cfg_res, reg_res) {
            mcp_bridge::attach_mcp_servers(&cfg, &mut reg).await;
            let tool_opt = reg.get("fs_read_file");
            assert!(tool_opt.is_some());
            if let Some(tool) = tool_opt {
                let spec = tool.spec().clone();
                assert_eq!(spec.tier, her_types::Tier::ReadOnly);
                let gate = PermissionGate::new(&PolicyOptions {
                    allow: cfg.policy.allow.clone(),
                    deny: cfg.policy.deny.clone(),
                    command_prefix_allowlist: cfg.policy.command_prefix_allowlist.clone(),
                    mode: ApprovalMode::Default,
                    tool_tier_overrides: cfg.policy.tool_tier_overrides.clone(),
                    write_roots: collect_write_roots(Some(Path::new("."))),
                    strict_unknown_tools: true,
                });
                let dec = gate.check("fs_read_file", spec.tier, None);
                assert!(dec.granted, "denied: {}", dec.reason);

                let mut args = std::collections::BTreeMap::new();
                args.insert("path".to_owned(), serde_json::json!("Cargo.toml"));
                let res = her_tools::execute_tool_call(
                    &reg,
                    &gate,
                    None,
                    &her_types::ToolCall {
                        id: her_types::ToolCallId::from("1"),
                        name: "fs_read_file".to_owned(),
                        args,
                    },
                    tokio_util::sync::CancellationToken::new(),
                )
                .await;
                assert_eq!(res.is_error, Some(false), "exec error: {}", res.content);
            }
        }
    }
}
