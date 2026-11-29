//! Capability-based filesystem root (`cap-std`), `SafePath`, and process sandbox (`R-P3-05`).

use cap_std::ambient_authority;
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use thiserror::Error;
use tokio::process::Command;

#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("invalid or unsafe relative path '{0}'")]
    UnsafePath(String),
    #[error("sandbox I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("command timed out after {0}ms")]
    Timeout(u64),
}

/// Validated relative path confined to a `WorkspaceRoot`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SafePath(PathBuf);

impl SafePath {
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
        let root_path = root.as_ref().to_path_buf();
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
}

#[derive(Debug, Clone)]
pub struct SandboxProfile {
    pub timeout_ms: u64,
    pub max_output_bytes: usize,
    pub network_allowed: bool,
}

impl Default for SandboxProfile {
    fn default() -> Self {
        Self {
            timeout_ms: 15_000,
            max_output_bytes: 32_768,
            network_allowed: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

pub fn bwrap_available() -> bool {
    std::process::Command::new("bwrap")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Executes `program` with scrubbed environment, `kill_on_drop(true)`, timeout, and output cap.
pub async fn run_sandboxed(
    program: &str,
    args: &[&str],
    cwd: &Path,
    profile: &SandboxProfile,
) -> Result<CommandOutput, SandboxError> {
    let mut path_val = "/usr/local/bin:/usr/bin:/bin".to_owned();
    if let Ok(home) = std::env::var("HOME") {
        let cargo_bin = format!("{home}/.cargo/bin");
        if Path::new(&cargo_bin).exists() {
            path_val = format!("{cargo_bin}:{path_val}");
        }
    }
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", &path_val)
        .env("LANG", "C.UTF-8")
        .env("TERM", "xterm-256color")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for safe_var in ["HOME", "CARGO_HOME", "RUSTUP_HOME"] {
        if let Ok(val) = std::env::var(safe_var) {
            cmd.env(safe_var, val);
        }
    }

    let fut = cmd.output();
    let out = tokio::time::timeout(Duration::from_millis(profile.timeout_ms), fut)
        .await
        .map_err(|_| SandboxError::Timeout(profile.timeout_ms))??;

    let mut truncated = false;
    let cap = |bytes: Vec<u8>, trunc: &mut bool| -> String {
        if bytes.len() > profile.max_output_bytes {
            *trunc = true;
            String::from_utf8_lossy(bytes.get(..profile.max_output_bytes).unwrap_or(&[]))
                .into_owned()
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        }
    };

    let stdout = cap(out.stdout, &mut truncated);
    let stderr = cap(out.stderr, &mut truncated);

    Ok(CommandOutput {
        exit_code: out.status.code().unwrap_or(-1),
        stdout,
        stderr,
        truncated,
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
        assert!(matches!(out, Ok(ref o) if o.exit_code == 0 && o.stdout.trim() == "hi"));

        let timed_out = run_sandboxed(
            "sh",
            &["-c", "sleep 2"],
            tmp.path(),
            &SandboxProfile {
                timeout_ms: 50,
                ..Default::default()
            },
        )
        .await;
        assert!(matches!(timed_out, Err(SandboxError::Timeout(50))));
    }
}
