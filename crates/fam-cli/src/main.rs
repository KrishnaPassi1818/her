//! `fam` CLI entrypoint (`R-P7-02`, `R-P7-04`).

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use fam_agent::{AgentConfig, Session};
use fam_config::{LoadConfigOptions, load_config, show_effective_json};
use fam_memory::{MemoryDatabase, migrate_fam_home};
use fam_provider::ollama::{OllamaConfig, OllamaProvider};
use fam_sandbox_core::bwrap_available;
use fam_tools::ToolRegistry;
use fam_trace::read_trace;
use fam_types::{AgentEvent, SessionCommand};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
    StreamJson,
}

#[derive(Parser)]
#[command(
    name = "fam",
    version,
    about = "fam: local-first Rust AI agent harness"
)]
struct Cli {
    /// Headless one-shot prompt mode
    #[arg(short = 'p', long = "print")]
    print_prompt: Option<String>,

    /// Output format for headless mode
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    output_format: OutputFormat,

    /// Model reference override (e.g. ollama:qwen3.5:4b)
    #[arg(long)]
    model: Option<String>,

    /// Role override (assistant, coder, router)
    #[arg(long)]
    role: Option<String>,

    /// Enforce local-only execution (disables cloud providers)
    #[arg(long)]
    local_only: bool,

    /// Override Ollama base URL
    #[arg(long)]
    ollama_url: Option<String>,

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
    /// Migrate legacy ~/.fam data
    Migrate {
        #[arg(long)]
        from: PathBuf,
        #[arg(long)]
        to: PathBuf,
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

fn run_doctor(json_out: bool) -> Result<()> {
    let (git_ok, git_det) = check_bin("git", "--version");
    let (soffice_ok, soffice_det) = check_bin("soffice", "--version");
    let bwrap_ok = bwrap_available();
    let checks = vec![
        DoctorCheck {
            component: "OS",
            ok: true,
            detail: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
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
            detail: if bwrap_ok {
                "available".to_owned()
            } else {
                "not installed".to_owned()
            },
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
    PathBuf::from(home).join(".fam/panic.lock")
}

async fn run_headless(
    prompt: String,
    fmt: OutputFormat,
    model: Option<String>,
    role: Option<String>,
    ollama_url: Option<String>,
) -> Result<()> {
    let provider = OllamaProvider::new(OllamaConfig {
        base_url: ollama_url.unwrap_or_else(|| "http://127.0.0.1:11434".to_owned()),
        ..Default::default()
    })?;
    let mut cfg = AgentConfig::default();
    if let Some(m) = model {
        cfg.model = m;
    }
    if let Some(r) = role {
        cfg.role = r;
    }

    let mut session = Session::spawn(Arc::new(provider), Arc::new(ToolRegistry::new()), cfg);
    session
        .send(SessionCommand::UserInput { text: prompt })
        .await?;

    while let Some(ev) = session.next_event().await {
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
                }
            }
            OutputFormat::Text => {
                if let AgentEvent::Finish { response, .. } = &ev {
                    println!("{response}");
                    break;
                }
            }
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

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    if let Some(prompt) = cli.print_prompt {
        return run_headless(
            prompt,
            cli.output_format,
            cli.model,
            cli.role,
            cli.ollama_url,
        )
        .await;
    }

    match cli.cmd {
        Some(SubCmd::Doctor { json }) => run_doctor(json)?,
        Some(SubCmd::Config {
            action: ConfigAction::Show { effective: _ },
        }) => {
            let cfg = load_config(&LoadConfigOptions {
                defaults_dir: Some(PathBuf::from("config")),
                cli_default_model: cli.model,
                cli_default_role: cli.role,
                ..Default::default()
            })?;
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
            let report = migrate_fam_home(&from, &to, dry_run)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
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
                std::fs::write(&lock, reason.unwrap_or_else(|| "fam panic".to_owned()))?;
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
        None => {
            println!(
                "fam interactive TUI: pass -p '<prompt>' for headless mode or --help for subcommands."
            );
        }
    }

    Ok(())
}
