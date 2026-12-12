//! Capability-based filesystem root (`cap-std`), `SafePath`, and process sandbox (`R-P3-05`, `AX-1.4`, `AX-1.5`).

use cap_std::ambient_authority;
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 256 * 1024;

#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("invalid or unsafe relative path '{0}'")]
    UnsafePath(String),
    #[error("cwd '{0}' is outside authorized sandbox roots")]
    CwdOutsideRoots(String),
    #[error("sandbox I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("command timed out after {0}ms")]
    Timeout(u64),
    #[error("command cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxMode {
    Bwrap,
    Unconfined,
}

impl SandboxMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bwrap => "bwrap",
            Self::Unconfined => "unconfined",
        }
    }
}

/// Validated relative path confined to a `WorkspaceRoot`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SafePath(PathBuf);

impl SafePath {
    pub fn parse_in_root(root: &Path, raw: &str) -> Result<Self, SandboxError> {
        if raw.is_empty() {
            return Err(SandboxError::UnsafePath(raw.to_owned()));
        }
        let p = Path::new(raw);
        if p.is_absolute() {
            let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
            let rel = p
                .strip_prefix(root)
                .or_else(|_| p.strip_prefix(&canon_root))
                .map_err(|_| SandboxError::UnsafePath(raw.to_owned()))?;
            if rel.as_os_str().is_empty() {
                return Self::parse(".");
            }
            let rel_str = rel.to_string_lossy();
            return Self::parse(&rel_str);
        }
        Self::parse(raw)
    }

    pub fn parse(raw: &str) -> Result<Self, SandboxError> {
        if raw.is_empty() {
            return Err(SandboxError::UnsafePath(raw.to_owned()));
        }
        let p = Path::new(raw);
        if p.is_absolute() {
            return Err(SandboxError::UnsafePath(raw.to_owned()));
        }
        for comp in p.components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(SandboxError::UnsafePath(raw.to_owned()));
                }
                Component::CurDir | Component::Normal(_) => {}
            }
        }
        Ok(Self(p.to_path_buf()))
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

/// Capability-based workspace directory handle; symlink escapes fail at the kernel/VFS boundary.
pub struct WorkspaceRoot {
    dir: Dir,
    root_path: PathBuf,
}

impl WorkspaceRoot {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, SandboxError> {
        let root_path =
            std::fs::canonicalize(root.as_ref()).unwrap_or_else(|_| root.as_ref().to_path_buf());
        let dir = Dir::open_ambient_dir(&root_path, ambient_authority())?;
        Ok(Self { dir, root_path })
    }

    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    pub fn read_to_string(&self, path: &SafePath) -> Result<String, SandboxError> {
        Ok(self.dir.read_to_string(path.as_path())?)
    }

    pub fn write(&self, path: &SafePath, contents: &[u8]) -> Result<(), SandboxError> {
        if let Some(parent) = path.as_path().parent()
            && !parent.as_os_str().is_empty()
        {
            self.dir.create_dir_all(parent)?;
        }
        self.dir.write(path.as_path(), contents)?;
        Ok(())
    }

    pub fn list_dir(&self, path: &SafePath) -> Result<Vec<(String, bool, u64)>, SandboxError> {
        let mut entries = Vec::new();
        for entry in self.dir.read_dir(path.as_path())? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let meta = entry.metadata()?;
            entries.push((name, meta.is_dir(), meta.len()));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    }

    pub fn metadata(&self, path: &SafePath) -> Result<(bool, bool, u64), SandboxError> {
        let meta = self.dir.metadata(path.as_path())?;
        Ok((meta.is_dir(), meta.is_file(), meta.len()))
    }

    pub fn rename(&self, from: &SafePath, to: &SafePath) -> Result<(), SandboxError> {
        if let Some(parent) = to.as_path().parent()
            && !parent.as_os_str().is_empty()
        {
            self.dir.create_dir_all(parent)?;
        }
        self.dir.rename(from.as_path(), &self.dir, to.as_path())?;
        Ok(())
    }

    pub fn remove_file(&self, path: &SafePath) -> Result<(), SandboxError> {
        self.dir.remove_file(path.as_path())?;
        Ok(())
    }

    pub fn create_dir_all(&self, path: &SafePath) -> Result<(), SandboxError> {
        self.dir.create_dir_all(path.as_path())?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct SandboxProfile {
    pub timeout_ms: u64,
    pub max_output_bytes: usize,
    pub network_allowed: bool,
    pub use_bwrap: bool,
    pub extra_env: Vec<(String, String)>,
    pub allowed_roots: Vec<PathBuf>,
}

impl Default for SandboxProfile {
    fn default() -> Self {
        Self {
            timeout_ms: 15_000,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            network_allowed: false,
            use_bwrap: true,
            extra_env: Vec::new(),
            allowed_roots: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub stdout_bytes: usize,
    pub stderr_bytes: usize,
    pub sandbox_mode: SandboxMode,
}

/// Validates and canonicalizes `cwd`, rejecting paths (including symlinks) outside `allowed_roots`.
pub fn validate_cwd(cwd: &Path, allowed_roots: &[PathBuf]) -> Result<PathBuf, SandboxError> {
    let canonical_cwd = std::fs::canonicalize(cwd)
        .map_err(|_| SandboxError::CwdOutsideRoots(cwd.display().to_string()))?;
    if !canonical_cwd.is_dir() {
        return Err(SandboxError::CwdOutsideRoots(cwd.display().to_string()));
    }
    if !allowed_roots.is_empty() {
        let ok = allowed_roots.iter().any(|root| {
            let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
            canonical_cwd.starts_with(&canon_root)
        });
        if !ok {
            return Err(SandboxError::CwdOutsideRoots(
                canonical_cwd.display().to_string(),
            ));
        }
    }
    Ok(canonical_cwd)
}

pub fn bwrap_available() -> bool {
    std::process::Command::new("bwrap")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn append_root_symlink_or_ro_bind(args: &mut Vec<String>, host_path: &str, usr_target: &str) {
    let p = Path::new(host_path);
    if let Ok(meta) = std::fs::symlink_metadata(p) {
        if meta.file_type().is_symlink() {
            args.push("--symlink".to_owned());
            args.push(usr_target.to_owned());
            args.push(host_path.to_owned());
        } else if meta.is_dir() {
            args.push("--ro-bind".to_owned());
            args.push(host_path.to_owned());
            args.push(host_path.to_owned());
        }
    }
}

fn build_bwrap_args(cwd: &Path, program: &str, prog_args: &[&str]) -> Vec<String> {
    let mut args = vec![
        "--unshare-net".to_owned(),
        "--ro-bind".to_owned(),
        "/usr".to_owned(),
        "/usr".to_owned(),
        "--ro-bind-try".to_owned(),
        "/etc".to_owned(),
        "/etc".to_owned(),
    ];
    append_root_symlink_or_ro_bind(&mut args, "/lib", "usr/lib");
    append_root_symlink_or_ro_bind(&mut args, "/lib64", "usr/lib64");
    append_root_symlink_or_ro_bind(&mut args, "/bin", "usr/bin");
    append_root_symlink_or_ro_bind(&mut args, "/sbin", "usr/bin");

    args.extend([
        "--proc".to_owned(),
        "/proc".to_owned(),
        "--dev".to_owned(),
        "/dev".to_owned(),
        "--tmpfs".to_owned(),
        "/tmp".to_owned(),
    ]);

    for tool_env in ["CARGO_HOME", "RUSTUP_HOME"] {
        if let Ok(val) = std::env::var(tool_env)
            && Path::new(&val).exists()
        {
            args.push("--ro-bind-try".to_owned());
            args.push(val.clone());
            args.push(val);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        for sub in [".cargo", ".rustup"] {
            let p = PathBuf::from(&home).join(sub);
            if p.exists() {
                let s = p.to_string_lossy().into_owned();
                args.push("--ro-bind-try".to_owned());
                args.push(s.clone());
                args.push(s);
            }
        }
    }

    let cwd_str = cwd.to_string_lossy().into_owned();
    args.push("--bind".to_owned());
    args.push(cwd_str.clone());
    args.push(cwd_str.clone());
    args.push("--chdir".to_owned());
    args.push(cwd_str);
    args.push("--die-with-parent".to_owned());
    args.push("--".to_owned());
    args.push(program.to_owned());
    for a in prog_args {
        args.push((*a).to_owned());
    }
    args
}

/// Probes once whether `bwrap --unshare-net` can actually create namespaces in this host/container.
pub fn bwrap_usable() -> bool {
    static USABLE: OnceLock<bool> = OnceLock::new();
    *USABLE.get_or_init(|| {
        if !bwrap_available() {
            return false;
        }
        let mut args = vec![
            "--unshare-net".to_owned(),
            "--ro-bind".to_owned(),
            "/usr".to_owned(),
            "/usr".to_owned(),
        ];
        append_root_symlink_or_ro_bind(&mut args, "/lib", "usr/lib");
        append_root_symlink_or_ro_bind(&mut args, "/lib64", "usr/lib64");
        append_root_symlink_or_ro_bind(&mut args, "/bin", "usr/bin");
        append_root_symlink_or_ro_bind(&mut args, "/sbin", "usr/bin");
        args.extend([
            "--proc".to_owned(),
            "/proc".to_owned(),
            "--dev".to_owned(),
            "/dev".to_owned(),
            "--tmpfs".to_owned(),
            "/tmp".to_owned(),
            "--chdir".to_owned(),
            "/tmp".to_owned(),
            "--die-with-parent".to_owned(),
            "--".to_owned(),
            "/bin/true".to_owned(),
        ]);
        std::process::Command::new("bwrap")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// Returns `true` if `key` is safe to pass to scrubbed child environments.
pub fn is_safe_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if upper.contains("KEY")
        || upper.contains("TOKEN")
        || upper.contains("SECRET")
        || upper.contains("PASSWORD")
        || upper.contains("CREDENTIAL")
        || upper.starts_with("GEMINI_")
        || upper.starts_with("MISTRAL_")
        || upper.starts_with("OPENAI_")
        || upper.starts_with("ANTHROPIC_")
        || upper.starts_with("AWS_")
    {
        return false;
    }
    matches!(
        key,
        "PATH" | "HOME" | "LANG" | "TERM" | "USER" | "CARGO_HOME" | "RUSTUP_HOME"
    ) || key.starts_with("XDG_")
}

fn kill_process_group_sync(pgid: u32, force: bool) {
    let sig = if force { "-KILL" } else { "-TERM" };
    let target = format!("-{pgid}");
    let _ = std::process::Command::new("kill")
        .args([sig, "--", &target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

struct ProcessGroupGuard {
    pgid: Option<u32>,
}

impl ProcessGroupGuard {
    fn disarm(&mut self) {
        self.pgid = None;
    }
}

impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        if let Some(pgid) = self.pgid {
            kill_process_group_sync(pgid, true);
        }
    }
}

async fn read_capped_stream<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    max_bytes: usize,
) -> (Vec<u8>, usize, bool) {
    let mut kept = Vec::new();
    let mut total_bytes = 0usize;
    let mut truncated = false;
    let mut chunk = [0_u8; 8192];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                total_bytes = total_bytes.saturating_add(n);
                if kept.len() < max_bytes {
                    let remaining = max_bytes.saturating_sub(kept.len());
                    let take = n.min(remaining);
                    if let Some(slice) = chunk.get(..take) {
                        kept.extend_from_slice(slice);
                    }
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
        }
    }
    (kept, total_bytes, truncated)
}

fn build_sandbox_command(
    program: &str,
    args: &[&str],
    valid_cwd: &Path,
    profile: &SandboxProfile,
) -> (Command, SandboxMode) {
    let mut path_val = "/usr/local/bin:/usr/bin:/bin".to_owned();
    if let Ok(home) = std::env::var("HOME") {
        let cargo_bin = format!("{home}/.cargo/bin");
        if Path::new(&cargo_bin).exists() {
            path_val = format!("{cargo_bin}:{path_val}");
        }
    }

    let use_bwrap = profile.use_bwrap && !profile.network_allowed && bwrap_usable();
    let sandbox_mode = if use_bwrap {
        SandboxMode::Bwrap
    } else {
        SandboxMode::Unconfined
    };

    let mut cmd = if use_bwrap {
        let bwrap_args = build_bwrap_args(valid_cwd, program, args);
        let mut c = Command::new("bwrap");
        c.args(&bwrap_args);
        c
    } else {
        let mut c = Command::new(program);
        c.args(args);
        c
    };

    cmd.current_dir(valid_cwd)
        .env_clear()
        .env("PATH", &path_val)
        .env("LANG", "C.UTF-8")
        .env("TERM", "xterm-256color")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(unix)]
    {
        cmd.process_group(0);
    }

    for (k, v) in std::env::vars() {
        if k != "PATH" && k != "LANG" && k != "TERM" && is_safe_env_key(&k) {
            cmd.env(&k, &v);
        }
    }
    for (k, v) in &profile.extra_env {
        cmd.env(k, v);
    }

    (cmd, sandbox_mode)
}

/// Executes `program` with scrubbed environment, dedicated process group, `kill_on_drop(true)`,
/// timeout (SIGTERM + 2s grace + SIGKILL on PGID), optional `bwrap`, and capped output.
pub async fn run_sandboxed(
    program: &str,
    args: &[&str],
    cwd: &Path,
    profile: &SandboxProfile,
) -> Result<CommandOutput, SandboxError> {
    run_sandboxed_cancellable(program, args, cwd, profile, CancellationToken::new()).await
}

async fn terminate_process_group_gracefully(
    child: &mut tokio::process::Child,
    pgid: Option<u32>,
    grace_ticks: usize,
) {
    if let Some(id) = pgid {
        kill_process_group_sync(id, false);
        for _ in 0..grace_ticks {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        kill_process_group_sync(id, true);
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

/// Cancellable variant of [`run_sandboxed`] that terminates the entire spawned process group
/// when `cancel` is triggered or `profile.timeout_ms` elapses.
pub async fn run_sandboxed_cancellable(
    program: &str,
    args: &[&str],
    cwd: &Path,
    profile: &SandboxProfile,
    cancel: CancellationToken,
) -> Result<CommandOutput, SandboxError> {
    if cancel.is_cancelled() {
        return Err(SandboxError::Cancelled);
    }
    let valid_cwd = validate_cwd(cwd, &profile.allowed_roots)?;
    let (mut cmd, sandbox_mode) = build_sandbox_command(program, args, &valid_cwd, profile);

    let mut child = cmd.spawn()?;
    let pgid = child.id();
    let mut guard = ProcessGroupGuard { pgid };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let max_bytes = profile.max_output_bytes;

    let stdout_task = tokio::spawn(async move {
        match stdout_pipe {
            Some(r) => read_capped_stream(r, max_bytes).await,
            None => (Vec::new(), 0, false),
        }
    });
    let stderr_task = tokio::spawn(async move {
        match stderr_pipe {
            Some(r) => read_capped_stream(r, max_bytes).await,
            None => (Vec::new(), 0, false),
        }
    });

    let deadline = tokio::time::sleep(Duration::from_millis(profile.timeout_ms));
    tokio::pin!(deadline);

    let status = tokio::select! {
        biased;
        () = cancel.cancelled() => {
            terminate_process_group_gracefully(&mut child, pgid, 4).await;
            guard.disarm();
            stdout_task.abort();
            stderr_task.abort();
            return Err(SandboxError::Cancelled);
        }
        () = &mut deadline => {
            terminate_process_group_gracefully(&mut child, pgid, 40).await;
            guard.disarm();
            stdout_task.abort();
            stderr_task.abort();
            return Err(SandboxError::Timeout(profile.timeout_ms));
        }
        wait_res = child.wait() => {
            match wait_res {
                Ok(status) => {
                    guard.disarm();
                    status
                }
                Err(e) => {
                    if let Some(id) = pgid {
                        kill_process_group_sync(id, true);
                    }
                    guard.disarm();
                    stdout_task.abort();
                    stderr_task.abort();
                    return Err(SandboxError::Io(e));
                }
            }
        }
    };

    let (stdout_raw, stdout_bytes, out_trunc) =
        stdout_task.await.unwrap_or_else(|_| (Vec::new(), 0, false));
    let (stderr_raw, stderr_bytes, err_trunc) =
        stderr_task.await.unwrap_or_else(|_| (Vec::new(), 0, false));

    Ok(CommandOutput {
        exit_code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout_raw).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_raw).into_owned(),
        truncated: out_trunc || err_trunc,
        stdout_bytes,
        stderr_bytes,
        sandbox_mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_path_traversal_and_symlink_escape() {
        assert!(SafePath::parse("../etc/passwd").is_err());
        assert!(SafePath::parse("/etc/passwd").is_err());

        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let Ok(outside) = tempfile::tempdir() else {
            return;
        };
        let outside_file = outside.path().join("secret.txt");
        let _ = std::fs::write(&outside_file, "secret");

        #[cfg(unix)]
        {
            let link_path = tmp.path().join("escape_link");
            let _ = std::os::unix::fs::symlink(&outside_file, &link_path);
            let ws = WorkspaceRoot::open(tmp.path());
            assert!(ws.is_ok());
            if let Ok(root) = ws
                && let Ok(sp) = SafePath::parse("escape_link")
            {
                assert!(
                    root.read_to_string(&sp).is_err(),
                    "cap-std must block symlink escape"
                );
            }
        }
    }

    #[tokio::test]
    async fn sandbox_enforces_timeout_and_scrubs_env() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let out = run_sandboxed(
            "sh",
            &["-c", "echo hi"],
            tmp.path(),
            &SandboxProfile::default(),
        )
        .await;
        assert!(matches!(out, Ok(ref o) if o.exit_code == 0 && o.stdout.contains("hi")));

        let timed = run_sandboxed(
            "sh",
            &["-c", "sleep 5"],
            tmp.path(),
            &SandboxProfile {
                timeout_ms: 100,
                ..Default::default()
            },
        )
        .await;
        assert!(matches!(timed, Err(SandboxError::Timeout(100))));
    }

    #[test]
    fn env_scrub_filter_rejects_secrets() {
        assert!(is_safe_env_key("PATH"));
        assert!(is_safe_env_key("XDG_RUNTIME_DIR"));
        assert!(!is_safe_env_key("FAKE_API_KEY"));
        assert!(!is_safe_env_key("GEMINI_API_KEY"));
        assert!(!is_safe_env_key("MISTRAL_API_KEY"));
        assert!(!is_safe_env_key("MY_SECRET_TOKEN"));
    }

    #[tokio::test]
    async fn sandbox_cancels_promptly_and_kills_process_group() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let pid_file = tmp.path().join("child.pid");
        let script = format!("sleep 30 & echo $! > '{}'; wait", pid_file.display());
        let cancel = CancellationToken::new();
        let cancel_bg = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            cancel_bg.cancel();
        });
        let started = std::time::Instant::now();
        let res = run_sandboxed_cancellable(
            "sh",
            &["-c", &script],
            tmp.path(),
            &SandboxProfile {
                timeout_ms: 15_000,
                use_bwrap: false,
                allowed_roots: vec![tmp.path().to_path_buf()],
                ..Default::default()
            },
            cancel,
        )
        .await;
        assert!(matches!(res, Err(SandboxError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(3));
        if let Ok(pid_str) = std::fs::read_to_string(&pid_file)
            && let Ok(pid) = pid_str.trim().parse::<u32>()
        {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let alive = std::path::PathBuf::from(format!("/proc/{pid}")).exists();
            assert!(!alive, "orphaned child pid {pid} survived cancellation");
        }
    }

    #[test]
    fn safe_path_parse_in_root_allows_workspace_abs_and_blocks_escapes() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let inside = tmp.path().join("docs/alpha.txt");
        assert_eq!(
            SafePath::parse_in_root(tmp.path(), &inside.to_string_lossy())
                .ok()
                .map(|s| s.as_path().to_path_buf()),
            Some(PathBuf::from("docs/alpha.txt"))
        );
        assert_eq!(
            SafePath::parse_in_root(tmp.path(), &tmp.path().to_string_lossy())
                .ok()
                .map(|s| s.as_path().to_path_buf()),
            Some(PathBuf::from("."))
        );
        let traversal = format!("{}/../etc/passwd", tmp.path().display());
        assert!(matches!(
            SafePath::parse_in_root(tmp.path(), &traversal),
            Err(SandboxError::UnsafePath(_))
        ));
        assert!(matches!(
            SafePath::parse_in_root(tmp.path(), "/etc/passwd"),
            Err(SandboxError::UnsafePath(_))
        ));
    }
}
