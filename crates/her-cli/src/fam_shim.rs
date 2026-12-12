//! Legacy `fam` CLI compatibility shim forwarding directly to the `aanya` executable.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn resolve_aanya_exe() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("aanya");
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from("aanya")
}

fn main() -> ExitCode {
    let target = resolve_aanya_exe();
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match Command::new(&target).args(&args).status() {
        Ok(status) => match status.code() {
            Some(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            None => ExitCode::from(1),
        },
        Err(err) => {
            #[allow(clippy::print_stderr)]
            {
                eprintln!(
                    "fam compatibility shim failed to invoke '{}': {err}",
                    target.display()
                );
            }
            ExitCode::from(1)
        }
    }
}
