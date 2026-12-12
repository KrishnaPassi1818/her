//! Low-level FFI and syscall boundary for `fam`.
//!
//! Per `plan-rust-migration.md` §5.3, `aanya-sys` is the **only** crate in the
//! workspace permitted to contain `unsafe` code. Every `unsafe` block must carry
//! a `// SAFETY:` comment and be listed in `docs/unsafe-audit.md`.

/// Returns the current process ID using safe `std::process::id`.
pub fn current_pid() -> u32 {
    std::process::id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_is_nonzero() {
        assert!(current_pid() > 0);
    }
}
