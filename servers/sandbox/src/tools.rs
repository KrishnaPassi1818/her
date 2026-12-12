use crate::protocol::{ToolAnnotation, ToolCallResult, ToolDefinition};
use her_sandbox_core::{
    run_sandboxed, validate_cwd, SandboxError, SandboxProfile, DEFAULT_MAX_OUTPUT_BYTES,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::process::Command;
use tokio::time::timeout;

static TRACKED_PIDS: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn register_tracked_pid(pid: u32) {
    if let Ok(mut set) = TRACKED_PIDS.lock() {
        set.insert(pid);
    }
}

pub fn is_tracked_pid(pid: u32) -> bool {
    TRACKED_PIDS
        .lock()
        .map(|set| set.contains(&pid))
        .unwrap_or(false)
}

pub fn all_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "run_command".into(),
            description: "Execute a shell command in the workspace environment with timeout and output capture.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "The shell command to execute" },
                    "cwd": { "type": "string", "description": "Working directory inside workspace roots (default: current directory)" },
                    "timeout_ms": { "type": "integer", "description": "Command execution timeout in milliseconds (default: 60000)" }
                },
                "required": ["command"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
        ToolDefinition {
            name: "run_script".into(),
            description: "Execute a script file from disk using a specified or inferred interpreter with arguments.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to the script file" },
                    "interpreter": { "type": "string", "description": "Interpreter executable (e.g. python3, node, bash, sh)" },
                    "args": { "type": "array", "items": { "type": "string" }, "description": "Arguments to pass to the script" },
                    "cwd": { "type": "string", "description": "Working directory inside workspace roots" },
                    "timeout_ms": { "type": "integer", "description": "Execution timeout in milliseconds (default: 60000)" }
                },
                "required": ["path"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
        ToolDefinition {
            name: "run_python".into(),
            description: "Execute a Python code snippet directly in the Python runtime.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "Python source code to execute" },
                    "timeout_ms": { "type": "integer", "description": "Execution timeout in milliseconds (default: 60000)" }
                },
                "required": ["code"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
        ToolDefinition {
            name: "run_node".into(),
            description: "Execute a JavaScript/TypeScript code snippet directly in the Node.js runtime.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "JavaScript code to execute" },
                    "timeout_ms": { "type": "integer", "description": "Execution timeout in milliseconds (default: 60000)" }
                },
                "required": ["code"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
        ToolDefinition {
            name: "run_shell".into(),
            description: "Execute a shell script string (bash/zsh/sh).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "script": { "type": "string", "description": "Shell script code to execute" },
                    "shell": { "type": "string", "description": "Shell executable (bash, zsh, sh; default bash)" },
                    "cwd": { "type": "string", "description": "Working directory inside workspace roots" },
                    "timeout_ms": { "type": "integer", "description": "Execution timeout in milliseconds (default: 60000)" }
                },
                "required": ["script"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
        ToolDefinition {
            name: "get_environment".into(),
            description: "Inspect the system environment, OS, architecture, and installed toolchains (python, node, git, rust, compilers).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "check_command".into(),
            description: "Check if a command or binary is available on the system PATH and inspect its version.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Command name to check (e.g. pytest, cargo, git, npm)" }
                },
                "required": ["command"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "get_process_status".into(),
            description: "Check if a process is running by PID and retrieve its status.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pid": { "type": "integer", "description": "Process ID to inspect" }
                },
                "required": ["pid"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "terminate_process".into(),
            description: "Terminate a sandbox-owned running process by PID.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pid": { "type": "integer", "description": "Process ID to terminate" },
                    "signal": { "type": "string", "description": "Signal to send (SIGTERM, SIGKILL; default SIGTERM)" },
                    "allow_untracked": { "type": "boolean", "description": "Tier-3 override to terminate a PID not started by the sandbox" }
                },
                "required": ["pid"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(false),
            }),
        },
        ToolDefinition {
            name: "run_code".into(),
            description: "Execute a snippet of code in a specified language (python, bash, node, sh).".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "language": { "type": "string", "enum": ["python", "bash", "node", "sh"], "description": "Programming language" },
                    "code": { "type": "string", "description": "Code string to execute" },
                    "timeout_ms": { "type": "integer", "description": "Execution timeout in milliseconds (default: 60000)" }
                },
                "required": ["language", "code"]
            }),
            annotations: Some(ToolAnnotation {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: Some(true),
            }),
        },
    ]
}

fn authorized_sandbox_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(std::fs::canonicalize(&cwd).unwrap_or(cwd));
    }
    if let Ok(raw) = std::env::var("HER_WRITE_ROOTS")
        .or_else(|_| std::env::var("AANYA_WRITE_ROOTS"))
        .or_else(|_| std::env::var("FAM_WRITE_ROOTS"))
    {
        for part in std::env::split_paths(&raw) {
            if !part.as_os_str().is_empty() {
                let c = std::fs::canonicalize(&part).unwrap_or(part);
                if !roots.contains(&c) {
                    roots.push(c);
                }
            }
        }
    }
    roots
}

fn resolve_path_relative_to_ws(p_str: &str, ws: &Path) -> PathBuf {
    if p_str == "~" {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home);
        }
    } else if let Some(stripped) = p_str.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(stripped);
        }
    }
    let p = Path::new(p_str);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        ws.join(p)
    }
}

pub async fn dispatch_tool_call(name: &str, args: Value) -> ToolCallResult {
    let clean = name.strip_prefix("sandbox_").unwrap_or(name);
    match clean {
        "run_command" => execute_run_command(args).await,
        "run_script" => execute_run_script(args).await,
        "run_python" => execute_run_python(args).await,
        "run_node" => execute_run_node(args).await,
        "run_shell" => execute_run_shell(args).await,
        "get_environment" => execute_get_environment().await,
        "check_command" => execute_check_command(args).await,
        "get_process_status" => execute_get_process_status(args).await,
        "terminate_process" => execute_terminate_process(args).await,
        "run_code" => execute_run_code(args).await,
        unknown => ToolCallResult::error(format!("Unknown tool: '{unknown}'")),
    }
}

fn build_profile(timeout_ms: u64, allowed_roots: Vec<PathBuf>) -> SandboxProfile {
    SandboxProfile {
        timeout_ms,
        max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
        network_allowed: false,
        use_bwrap: true,
        extra_env: Vec::new(),
        allowed_roots,
    }
}

pub async fn execute_run_command(args: Value) -> ToolCallResult {
    let command_str = match args.get("command").and_then(|v| v.as_str()) {
        Some(c) if !c.trim().is_empty() => c.trim(),
        _ => return ToolCallResult::error("Missing or empty 'command' parameter"),
    };

    let roots = authorized_sandbox_roots();
    let ws = roots.first().cloned().unwrap_or_else(|| PathBuf::from("."));
    let requested_cwd = args
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(|s| resolve_path_relative_to_ws(s, &ws))
        .unwrap_or(ws);

    let cwd = match validate_cwd(&requested_cwd, &roots) {
        Ok(c) => c,
        Err(e) => return ToolCallResult::error(e.to_string()),
    };

    let timeout_ms = args
        .get("timeout_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(60000)
        .min(300000);

    let start_time = std::time::Instant::now();
    let profile = build_profile(timeout_ms, roots);
    let res = run_sandboxed("bash", &["-c", command_str], &cwd, &profile).await;
    let duration_ms = start_time.elapsed().as_millis() as u64;

    match res {
        Ok(out) => {
            let success = out.exit_code == 0;
            let result_json = json!({
                "command": command_str,
                "cwd": cwd.to_string_lossy(),
                "exit_code": out.exit_code,
                "success": success,
                "duration_ms": duration_ms,
                "stdout": out.stdout,
                "stderr": out.stderr,
                "truncated": out.truncated,
                "stdout_bytes": out.stdout_bytes,
                "stderr_bytes": out.stderr_bytes,
                "sandbox_mode": out.sandbox_mode.as_str(),
            });

            if success {
                ToolCallResult::success(result_json.to_string())
            } else {
                let mut tr = ToolCallResult::error(format!(
                    "Command exited with code {} [sandbox_mode={}]:\nSTDOUT:\n{}\nSTDERR:\n{}",
                    out.exit_code,
                    out.sandbox_mode.as_str(),
                    out.stdout,
                    out.stderr
                ));
                tr.is_error = Some(true);
                tr
            }
        }
        Err(SandboxError::Timeout(ms)) => {
            ToolCallResult::error(format!("Command timed out after {ms}ms"))
        }
        Err(e) => ToolCallResult::error(format!("Failed to execute process: {e}")),
    }
}

pub async fn execute_run_script(args: Value) -> ToolCallResult {
    let roots = authorized_sandbox_roots();
    let ws = roots.first().cloned().unwrap_or_else(|| PathBuf::from("."));

    let script_path = match args.get("path").and_then(|v| v.as_str()) {
        Some(p) => resolve_path_relative_to_ws(p, &ws),
        None => return ToolCallResult::error("Missing 'path' parameter"),
    };

    if !script_path.exists() {
        return ToolCallResult::error(format!(
            "Script file '{}' does not exist",
            script_path.display()
        ));
    }

    let ext = script_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let default_interp = match ext {
        "py" => "python3",
        "js" | "mjs" | "cjs" => "node",
        "sh" | "bash" => "bash",
        "zsh" => "zsh",
        _ => "bash",
    };

    let interp = args
        .get("interpreter")
        .and_then(|v| v.as_str())
        .unwrap_or(default_interp);

    let script_args: Vec<String> = args
        .get("args")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let requested_cwd = args
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(|s| resolve_path_relative_to_ws(s, &ws))
        .unwrap_or_else(|| script_path.parent().map(|p| p.to_path_buf()).unwrap_or(ws));

    let cwd = match validate_cwd(&requested_cwd, &roots) {
        Ok(c) => c,
        Err(e) => return ToolCallResult::error(e.to_string()),
    };

    let timeout_ms = args
        .get("timeout_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(60000)
        .min(300000);

    let script_str = script_path.to_string_lossy().into_owned();
    let mut argv: Vec<&str> = Vec::with_capacity(script_args.len() + 1);
    argv.push(&script_str);
    for a in &script_args {
        argv.push(a.as_str());
    }

    let start_time = std::time::Instant::now();
    let profile = build_profile(timeout_ms, roots);
    let res = run_sandboxed(interp, &argv, &cwd, &profile).await;
    let duration_ms = start_time.elapsed().as_millis() as u64;

    match res {
        Ok(out) => {
            let success = out.exit_code == 0;
            let res_json = json!({
                "script": script_str,
                "interpreter": interp,
                "exit_code": out.exit_code,
                "success": success,
                "duration_ms": duration_ms,
                "stdout": out.stdout,
                "stderr": out.stderr,
                "truncated": out.truncated,
                "stdout_bytes": out.stdout_bytes,
                "stderr_bytes": out.stderr_bytes,
                "sandbox_mode": out.sandbox_mode.as_str(),
            });

            if success {
                ToolCallResult::success(res_json.to_string())
            } else {
                ToolCallResult::error(format!(
                    "Script failed with code {} [sandbox_mode={}]:\nSTDOUT:\n{}\nSTDERR:\n{}",
                    out.exit_code,
                    out.sandbox_mode.as_str(),
                    out.stdout,
                    out.stderr
                ))
            }
        }
        Err(SandboxError::Timeout(ms)) => {
            ToolCallResult::error(format!("Script execution timed out after {ms}ms"))
        }
        Err(e) => ToolCallResult::error(format!("Failed to spawn {interp}: {e}")),
    }
}

pub async fn execute_run_python(args: Value) -> ToolCallResult {
    let mut modified = args;
    if let Value::Object(ref mut map) = modified {
        map.insert("language".into(), json!("python"));
    }
    execute_run_code(modified).await
}

pub async fn execute_run_node(args: Value) -> ToolCallResult {
    let mut modified = args;
    if let Value::Object(ref mut map) = modified {
        map.insert("language".into(), json!("node"));
    }
    execute_run_code(modified).await
}

pub async fn execute_run_shell(args: Value) -> ToolCallResult {
    let script = match args.get("script").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return ToolCallResult::error("Missing 'script' parameter"),
    };

    let shell = args.get("shell").and_then(|v| v.as_str()).unwrap_or("bash");
    if !matches!(shell, "bash" | "sh" | "zsh") {
        return ToolCallResult::error(format!("Unsupported shell '{shell}'"));
    }

    let roots = authorized_sandbox_roots();
    let ws = roots.first().cloned().unwrap_or_else(|| PathBuf::from("."));
    let requested_cwd = args
        .get("cwd")
        .and_then(|v| v.as_str())
        .map(|s| resolve_path_relative_to_ws(s, &ws))
        .unwrap_or(ws);

    let cwd = match validate_cwd(&requested_cwd, &roots) {
        Ok(c) => c,
        Err(e) => return ToolCallResult::error(e.to_string()),
    };

    let timeout_ms = args
        .get("timeout_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(60000)
        .min(300000);

    let start_time = std::time::Instant::now();
    let profile = build_profile(timeout_ms, roots);
    let res = run_sandboxed(shell, &["-c", script], &cwd, &profile).await;
    let duration_ms = start_time.elapsed().as_millis() as u64;

    match res {
        Ok(out) => {
            let success = out.exit_code == 0;
            let res_json = json!({
                "shell": shell,
                "exit_code": out.exit_code,
                "success": success,
                "duration_ms": duration_ms,
                "stdout": out.stdout,
                "stderr": out.stderr,
                "truncated": out.truncated,
                "stdout_bytes": out.stdout_bytes,
                "stderr_bytes": out.stderr_bytes,
                "sandbox_mode": out.sandbox_mode.as_str(),
            });

            if success {
                ToolCallResult::success(res_json.to_string())
            } else {
                ToolCallResult::error(format!(
                    "Shell execution exited with code {} [sandbox_mode={}]:\n{}\n{}",
                    out.exit_code,
                    out.sandbox_mode.as_str(),
                    out.stderr,
                    out.stdout
                ))
            }
        }
        Err(SandboxError::Timeout(ms)) => {
            ToolCallResult::error(format!("Shell script timed out after {ms}ms"))
        }
        Err(e) => ToolCallResult::error(format!("Failed to spawn shell '{shell}': {e}")),
    }
}

pub async fn execute_get_environment() -> ToolCallResult {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let cur_dir = std::env::current_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();

    async fn check_tool(bin: &str, arg: &str) -> Option<String> {
        let mut cmd = Command::new(bin);
        cmd.arg(arg).stdin(std::process::Stdio::null());
        if let Ok(Ok(out)) = timeout(Duration::from_millis(2000), cmd.output()).await {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let first_line = s.lines().next().unwrap_or("").to_string();
                return Some(first_line);
            }
        }
        None
    }

    let python_ver = check_tool("python3", "--version").await;
    let node_ver = check_tool("node", "--version").await;
    let cargo_ver = check_tool("cargo", "--version").await;
    let rustc_ver = check_tool("rustc", "--version").await;
    let git_ver = check_tool("git", "--version").await;
    let pnpm_ver = check_tool("pnpm", "--version").await;

    let res_json = json!({
        "os": os,
        "arch": arch,
        "current_directory": cur_dir,
        "home": home,
        "bwrap_usable": her_sandbox_core::bwrap_usable(),
        "toolchains": {
            "python": python_ver,
            "node": node_ver,
            "cargo": cargo_ver,
            "rustc": rustc_ver,
            "git": git_ver,
            "pnpm": pnpm_ver
        }
    });

    ToolCallResult::success(res_json.to_string())
}

pub async fn execute_check_command(args: Value) -> ToolCallResult {
    let cmd_name = match args.get("command").and_then(|v| v.as_str()) {
        Some(c) if !c.trim().is_empty() => c.trim(),
        _ => return ToolCallResult::error("Missing 'command' parameter"),
    };

    let mut which_cmd = Command::new("which");
    which_cmd.arg(cmd_name).stdin(std::process::Stdio::null());

    let which_res = timeout(Duration::from_millis(2000), which_cmd.output()).await;

    let (exists, path) = match which_res {
        Ok(Ok(output)) if output.status.success() => {
            let p = String::from_utf8_lossy(&output.stdout).trim().to_string();
            (true, Some(p))
        }
        _ => (false, None),
    };

    let mut version = None;
    if exists {
        for v_flag in &["--version", "-v", "version"] {
            let mut v_cmd = Command::new(cmd_name);
            v_cmd.arg(v_flag).stdin(std::process::Stdio::null());
            if let Ok(Ok(out)) = timeout(Duration::from_millis(2000), v_cmd.output()).await {
                if out.status.success() {
                    let out_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !out_str.is_empty() {
                        version = Some(out_str.lines().next().unwrap_or("").to_string());
                        break;
                    }
                }
            }
        }
    }

    let res_json = json!({
        "command": cmd_name,
        "exists": exists,
        "path": path,
        "version": version
    });

    ToolCallResult::success(res_json.to_string())
}

pub async fn execute_get_process_status(args: Value) -> ToolCallResult {
    let pid = match args.get("pid").and_then(|v| v.as_i64()) {
        Some(p) if p > 0 => p,
        _ => return ToolCallResult::error("Missing or invalid 'pid' parameter"),
    };

    #[cfg(unix)]
    {
        let is_running = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        let res_json = json!({
            "pid": pid,
            "running": is_running,
            "owned_by_sandbox": u32::try_from(pid).map(is_tracked_pid).unwrap_or(false),
            "status": if is_running { "running" } else { "not running or dead" }
        });
        ToolCallResult::success(res_json.to_string())
    }

    #[cfg(not(unix))]
    {
        ToolCallResult::error("get_process_status is only implemented on Unix")
    }
}

pub async fn execute_terminate_process(args: Value) -> ToolCallResult {
    let pid_i64 = match args.get("pid").and_then(|v| v.as_i64()) {
        Some(p) if p > 1 => p,
        Some(1) => return ToolCallResult::error("Refusing to terminate PID 1"),
        _ => return ToolCallResult::error("Missing or invalid 'pid' parameter"),
    };

    let pid_u32 = match u32::try_from(pid_i64) {
        Ok(p) => p,
        Err(_) => return ToolCallResult::error("PID out of range"),
    };

    if pid_u32 == std::process::id() {
        return ToolCallResult::error("Refusing to terminate sandbox process itself");
    }

    let allow_untracked = args
        .get("allow_untracked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if !is_tracked_pid(pid_u32) && !allow_untracked {
        return ToolCallResult::error(format!(
            "Refusing to terminate untracked PID {pid_u32}: not started by sandbox"
        ));
    }

    let sig_name = args
        .get("signal")
        .and_then(|v| v.as_str())
        .unwrap_or("SIGTERM");

    #[cfg(unix)]
    {
        let sig = match sig_name {
            "SIGKILL" => "-KILL",
            "SIGINT" => "-INT",
            _ => "-TERM",
        };

        let status = std::process::Command::new("kill")
            .args([sig, &pid_u32.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match status {
            Ok(s) if s.success() => ToolCallResult::success(
                json!({
                    "pid": pid_u32,
                    "signal": sig_name,
                    "status": "terminated"
                })
                .to_string(),
            ),
            Ok(s) => ToolCallResult::error(format!(
                "Failed to send {sig_name} to PID {pid_u32}: exit {s}"
            )),
            Err(err) => {
                ToolCallResult::error(format!("Failed to send {sig_name} to PID {pid_u32}: {err}"))
            }
        }
    }

    #[cfg(not(unix))]
    {
        ToolCallResult::error("terminate_process is only implemented on Unix")
    }
}

pub async fn execute_run_code(args: Value) -> ToolCallResult {
    let language = match args.get("language").and_then(|v| v.as_str()) {
        Some(l) => l.to_lowercase(),
        None => return ToolCallResult::error("Missing 'language' parameter"),
    };

    let code = match args.get("code").and_then(|v| v.as_str()) {
        Some(c) => c,
        None => return ToolCallResult::error("Missing 'code' parameter"),
    };

    let timeout_ms = args
        .get("timeout_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(60000)
        .min(300000);

    let extension = match language.as_str() {
        "python" | "py" | "python3" => "py",
        "bash" | "sh" => "sh",
        "node" | "js" | "javascript" => "js",
        unknown => return ToolCallResult::error(format!("Unsupported language: '{unknown}'")),
    };

    let roots = authorized_sandbox_roots();
    let ws = roots.first().cloned().unwrap_or_else(|| PathBuf::from("."));
    let cwd = match validate_cwd(&ws, &roots) {
        Ok(c) => c,
        Err(e) => return ToolCallResult::error(e.to_string()),
    };

    let now_nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_file = cwd.join(format!(
        ".her_code_{}_{}.{}",
        std::process::id(),
        now_nanos,
        extension
    ));

    if let Err(e) = tokio::fs::write(&tmp_file, code).await {
        return ToolCallResult::error(format!("Failed to write temporary script file: {e}"));
    }

    let bin = match extension {
        "py" => "python3",
        "sh" => "bash",
        "js" => "node",
        _ => "bash",
    };

    let tmp_str = tmp_file.to_string_lossy().into_owned();
    let profile = build_profile(timeout_ms, roots);
    let res = run_sandboxed(bin, &[&tmp_str], &cwd, &profile).await;
    let _ = tokio::fs::remove_file(&tmp_file).await;

    match res {
        Ok(out) => {
            let success = out.exit_code == 0;
            let result_json = json!({
                "language": language,
                "exit_code": out.exit_code,
                "success": success,
                "stdout": out.stdout,
                "stderr": out.stderr,
                "truncated": out.truncated,
                "stdout_bytes": out.stdout_bytes,
                "stderr_bytes": out.stderr_bytes,
                "sandbox_mode": out.sandbox_mode.as_str(),
            });

            if success {
                ToolCallResult::success(result_json.to_string())
            } else {
                ToolCallResult::error(format!(
                    "Execution failed (code {}) [sandbox_mode={}]:\n{}\n{}",
                    out.exit_code,
                    out.sandbox_mode.as_str(),
                    out.stderr,
                    out.stdout
                ))
            }
        }
        Err(SandboxError::Timeout(ms)) => {
            ToolCallResult::error(format!("Execution timed out after {ms}ms"))
        }
        Err(e) => ToolCallResult::error(format!("Failed to spawn {bin}: {e}")),
    }
}
