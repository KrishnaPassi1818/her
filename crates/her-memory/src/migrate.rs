//! Legacy `~/.fam` -> `~/.aanya` data migration (`aanya migrate`, `R-P2-06`).

use crate::db::{MemoryDatabase, MemoryError};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MigrateError {
    #[error("migration I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("memory DB migration error: {0}")]
    Memory(#[from] MemoryError),
    #[error("source directory does not exist: {0}")]
    MissingSource(PathBuf),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrateReport {
    pub dry_run: bool,
    pub copied_configs: usize,
    pub copied_traces: usize,
    pub copied_sessions: usize,
    pub memory_items_verified: usize,
}

fn copy_dir_files(src: &Path, dst: &Path, dry_run: bool) -> Result<usize, std::io::Error> {
    if !src.is_dir() {
        return Ok(0);
    }
    let mut count = 0_usize;
    if !dry_run {
        std::fs::create_dir_all(dst)?;
    }
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            count += copy_dir_files(&path, &target, dry_run)?;
        } else if path.is_file() {
            if !dry_run {
                std::fs::copy(&path, &target)?;
            }
            count += 1;
        }
    }
    Ok(count)
}

/// Imports configs, traces, sessions, and SQLite memory DB from `from_dir` to `to_dir`.
/// Idempotent and supports `dry_run`. Backs up existing configs before overwriting.
pub fn migrate_legacy_home(
    from_dir: &Path,
    to_dir: &Path,
    dry_run: bool,
) -> Result<MigrateReport, MigrateError> {
    if !from_dir.is_dir() {
        return Err(MigrateError::MissingSource(from_dir.to_path_buf()));
    }

    let mut report = MigrateReport {
        dry_run,
        ..Default::default()
    };

    if !dry_run {
        std::fs::create_dir_all(to_dir)?;
    }

    // 1. Back up source TOML configs and copy top-level *.toml or config/*.toml
    for entry in std::fs::read_dir(from_dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.is_file() && p.extension().is_some_and(|e| e == "toml") {
            if !dry_run {
                let backup_dir = from_dir.join("backup-pre-aanya");
                std::fs::create_dir_all(&backup_dir)?;
                let _ = std::fs::copy(&p, backup_dir.join(entry.file_name()));
                std::fs::copy(&p, to_dir.join(entry.file_name()))?;
            }
            report.copied_configs += 1;
        }
    }
    report.copied_configs +=
        copy_dir_files(&from_dir.join("config"), &to_dir.join("config"), dry_run)?;

    // 2. Traces & sessions
    report.copied_traces =
        copy_dir_files(&from_dir.join("traces"), &to_dir.join("traces"), dry_run)?;
    report.copied_sessions = copy_dir_files(
        &from_dir.join("sessions"),
        &to_dir.join("sessions"),
        dry_run,
    )?;

    // 3. SQLite memory DB (supports both `from/memory.sqlite` and `from/db/memory.sqlite`)
    let src_db = if from_dir.join("db/memory.sqlite").is_file() {
        Some(from_dir.join("db/memory.sqlite"))
    } else if from_dir.join("memory.sqlite").is_file() {
        Some(from_dir.join("memory.sqlite"))
    } else {
        None
    };

    if let Some(db_path) = src_db {
        let src = MemoryDatabase::open_read_only(&db_path)?;
        let items = src.list_active(10_000)?;
        report.memory_items_verified = items.len();
        if !dry_run {
            let dst_db_path = to_dir.join("db/memory.sqlite");
            if let Some(parent) = dst_db_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if dst_db_path.exists() {
                let backup = to_dir.join("db/memory.sqlite.bak");
                let _ = std::fs::copy(&dst_db_path, backup);
            }
            std::fs::copy(&db_path, &dst_db_path)?;
            let dst = MemoryDatabase::open(&dst_db_path)?;
            let _ = dst.list_active(1)?;
        }
    }

    Ok(report)
}

/// Backward-compatible alias for [`migrate_legacy_home`].
pub fn migrate_fam_home(
    from_dir: &Path,
    to_dir: &Path,
    dry_run: bool,
) -> Result<MigrateReport, MigrateError> {
    migrate_legacy_home(from_dir, to_dir, dry_run)
}

/// Performs a one-time non-destructive migration from `legacy_dir` (`~/.fam`) to
/// `target_dir` (`~/.aanya`) if `legacy_dir` exists and `target_dir` has not yet been initialized.
pub fn ensure_migrated_home(
    legacy_dir: &Path,
    target_dir: &Path,
) -> Result<Option<MigrateReport>, MigrateError> {
    let marker = target_dir.join(".migrated-from-fam");
    if marker.exists() || target_dir.exists() || !legacy_dir.is_dir() {
        return Ok(None);
    }
    let report = migrate_legacy_home(legacy_dir, target_dir, false)?;
    std::fs::write(marker, format!("migrated from {}\n", legacy_dir.display()))?;
    Ok(Some(report))
}
