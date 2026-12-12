use aanya_tui::{
    app::App,
    event::{Event, EventHandler},
    protocol::{FromTuiMessage, ToTuiMessage},
    ui,
};
use anyhow::{bail, Context, Result};
use clap::Parser;
use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{
    io::{self, BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

#[derive(Parser, Debug)]
#[command(
    name = "aanya-tui",
    version,
    about = "Ratatui TUI frontend for Aanya agent harness"
)]
struct Args {
    /// Connect directly to standard input/output for IPC
    #[arg(long)]
    stdio: bool,

    /// Command to spawn the backend harness process (executable followed by space-separated arguments, no shell)
    #[arg(long)]
    backend_cmd: Option<String>,

    /// Explicit backend executable path (preferred over --backend-cmd)
    #[arg(long)]
    backend_bin: Option<String>,

    /// Arguments passed directly to --backend-bin
    #[arg(long = "backend-arg", allow_hyphen_values = true)]
    backend_args: Vec<String>,

    /// Initial model
    #[arg(long)]
    model: Option<String>,

    /// Initial role
    #[arg(long)]
    role: Option<String>,
}

fn find_sibling_aanya() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("aanya");
            if sibling.is_file() {
                return sibling.to_string_lossy().into_owned();
            }
        }
    }
    "aanya".to_owned()
}

fn main() -> Result<()> {
    let args = Args::parse();

    // Channel for messages from backend to TUI
    let (backend_tx, backend_rx) = mpsc::channel::<ToTuiMessage>();

    // Channel for messages from TUI to backend
    let (tui_tx, tui_rx) = mpsc::channel::<FromTuiMessage>();

    // Determine backend connection without invoking a shell (`sh -c`).
    let (prog, prog_args): (String, Vec<String>) = if let Some(bin) = &args.backend_bin {
        (bin.clone(), args.backend_args.clone())
    } else if let Some(cmd_str) = &args.backend_cmd {
        let mut parts = cmd_str.split_whitespace();
        match parts.next() {
            Some(prog) => (
                prog.to_owned(),
                parts.map(ToOwned::to_owned).collect::<Vec<String>>(),
            ),
            None => bail!("--backend-cmd must not be empty"),
        }
    } else if args.stdio {
        bail!("--stdio IPC mode requires --backend-bin or --backend-cmd; run `aanya` for the interactive TUI");
    } else {
        let mut default_args = Vec::new();
        if let Some(m) = &args.model {
            default_args.push("--model".to_owned());
            default_args.push(m.clone());
        }
        if let Some(r) = &args.role {
            default_args.push("--role".to_owned());
            default_args.push(r.clone());
        }
        default_args.push("tui-backend".to_owned());
        (find_sibling_aanya(), default_args)
    };

    let mut child = Command::new(&prog)
        .args(&prog_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to spawn backend process: {prog}"))?;

    let child_stdout = child.stdout.take().context("Failed to open child stdout")?;
    let mut child_stdin = child.stdin.take().context("Failed to open child stdin")?;
    let child_stderr = child.stderr.take().context("Failed to open child stderr")?;

    let stderr_tail = Arc::new(Mutex::new(Vec::<String>::new()));
    let stderr_tail_writer = Arc::clone(&stderr_tail);

    // Drain backend stderr so it never corrupts the raw TUI screen or blocks the pipe.
    thread::spawn(move || {
        let reader = BufReader::new(child_stderr);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(mut buf) = stderr_tail_writer.lock() {
                if buf.len() >= 12 {
                    buf.remove(0);
                }
                buf.push(trimmed.to_owned());
            }
        }
    });

    // Reader thread: child stdout -> backend_tx
    thread::spawn(move || {
        let reader = BufReader::new(child_stdout);
        let mut saw_exit = false;
        for line_res in reader.lines() {
            match line_res {
                Ok(line) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<ToTuiMessage>(trimmed) {
                        Ok(msg) => {
                            if matches!(msg, ToTuiMessage::Exit) {
                                saw_exit = true;
                            }
                            if backend_tx.send(msg).is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            let _ = backend_tx.send(ToTuiMessage::Warning {
                                message: format!("Backend IPC parse error: {err}"),
                            });
                        }
                    }
                }
                Err(_) => break,
            }
        }
        if !saw_exit {
            let detail = stderr_tail
                .lock()
                .ok()
                .filter(|b| !b.is_empty())
                .map(|b| b.join(" | "))
                .unwrap_or_else(|| "backend closed connection unexpectedly".to_owned());
            let _ = backend_tx.send(ToTuiMessage::Error {
                message: format!("Backend exited: {detail}"),
            });
        }
    });

    // Writer thread: tui_rx -> child stdin
    thread::spawn(move || {
        while let Ok(msg) = tui_rx.recv() {
            if let Ok(json) = serde_json::to_string(&msg) {
                if writeln!(child_stdin, "{}", json).is_err() {
                    break;
                }
                let _ = child_stdin.flush();
            }
        }
    });

    // Run terminal TUI loop
    let tui_res = run_tui(backend_rx, tui_tx, args.model, args.role);

    // Give the backend a moment to exit after stdin closes, then reap cleanly.
    for _ in 0..10 {
        match child.try_wait() {
            Ok(Some(_)) => return tui_res,
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();

    tui_res
}

fn run_tui(
    backend_rx: mpsc::Receiver<ToTuiMessage>,
    tui_tx: mpsc::Sender<FromTuiMessage>,
    initial_model: Option<String>,
    initial_role: Option<String>,
) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new();
    if let Some(m) = initial_model {
        app.status.model = m;
    }
    if let Some(r) = initial_role {
        app.status.role = r;
    }

    let event_handler = EventHandler::new(Duration::from_millis(50));

    loop {
        // Drain any incoming backend messages
        while let Ok(msg) = backend_rx.try_recv() {
            app.apply_backend_message(msg);
        }

        // Draw UI
        terminal.draw(|f| ui::render_app(f, &app))?;

        if app.should_quit {
            break;
        }

        // Wait for next event
        match event_handler.next() {
            Ok(Event::Key(key)) => {
                if let Some(out_msg) = app.handle_key(key) {
                    let _ = tui_tx.send(out_msg);
                }
            }
            Ok(Event::Tick) => {
                app.tick();
            }
            Ok(Event::Resize(_, _)) => {
                // Ratatui handles resize on redraw
            }
            Err(_) => break,
        }
    }

    // Clean exit
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Args;
    use clap::Parser;

    #[test]
    fn parses_hyphenated_backend_args() {
        let parsed = Args::try_parse_from([
            "aanya-tui",
            "--backend-bin",
            "/usr/local/bin/aanya",
            "--backend-arg",
            "--no-log",
            "--backend-arg",
            "--approval-mode",
            "--backend-arg",
            "default",
            "--backend-arg",
            "tui-backend",
        ]);
        assert!(parsed.is_ok());
        if let Ok(args) = parsed {
            assert_eq!(args.backend_bin.as_deref(), Some("/usr/local/bin/aanya"));
            assert_eq!(
                args.backend_args,
                vec!["--no-log", "--approval-mode", "default", "tui-backend"]
            );
        }
    }
}
