//! Legacy `~/.aanya` / `~/.fam` and XDG `aanya` -> HER data & config migration (`her migrate`).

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
    #[error("invalid TOML configuration in {file}: {message}")]
    InvalidConfig { file: PathBuf, message: String },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrateReport {
    pub dry_run: bool,
    pub copied_configs: usize,
    pub skipped_existing_configs: usize,
    pub validated_configs: usize,
    pub copied_traces: usize,
    pub copied_sessions: usize,
    pub copied_other_files: usize,
    pub memory_items_verified: usize,
    pub backup_dir: Option<PathBuf>,
    pub manual_review_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XdgMigrateEntry {
    pub label: String,
    pub from: PathBuf,
    pub to: PathBuf,
    pub report: MigrateReport,
}

fn validate_toml_file(path: &Path) -> Result<(), MigrateError> {
    let raw = std::fs::read_to_string(path)?;
    toml::from_str::<toml::Value>(&raw).map_err(|err| MigrateError::InvalidConfig {
        file: path.to_path_buf(),
        message: err.message().to_owned(),
    })?;
    Ok(())
}

fn copy_dir_non_destructive(
    src: &Path,
    dst: &Path,
    dry_run: bool,
    validate_toml: bool,
    report: &mut MigrateReport,
    is_config_dir: bool,
) -> Result<(), MigrateError> {
    if !src.is_dir() {
        return Ok(());
    }
    if !dry_run {
        std::fs::create_dir_all(dst)?;
    }
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        if name == "backup-pre-her" || name == "backup-pre-aanya" {
            continue;
        }
        let target = dst.join(&name);
        if path.is_dir() {
            copy_dir_non_destructive(
                &path,
                &target,
                dry_run,
                validate_toml,
                report,
                is_config_dir,
            )?;
        } else if path.is_file() {
            let is_toml = path.extension().is_some_and(|e| e == "toml");
            if is_toml && validate_toml {
                validate_toml_file(&path)?;
                report.validated_configs += 1;
            }
            if target.exists() {
                if is_config_dir || is_toml {
                    report.skipped_existing_configs += 1;
                    report.manual_review_paths.push(target);
                }
                continue;
            }
            if !dry_run {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(&path, &target)?;
            }
            if is_config_dir || is_toml {
                report.copied_configs += 1;
            } else {
                report.copied_other_files += 1;
            }
        }
    }
    Ok(())
}

fn migrate_top_level_tomls(
    from_dir: &Path,
    to_dir: &Path,
    dry_run: bool,
    report: &mut MigrateReport,
) -> Result<(), MigrateError> {
    let backup_dir = from_dir.join("backup-pre-her");
    let mut created_backup = false;

    for entry in std::fs::read_dir(from_dir)? {
        let entry = entry?;
        let p = entry.path();
        if p.is_file() && p.extension().is_some_and(|e| e == "toml") {
            validate_toml_file(&p)?;
            report.validated_configs += 1;
            if !dry_run {
                std::fs::create_dir_all(&backup_dir)?;
                created_backup = true;
                let backup_target = backup_dir.join(entry.file_name());
                if !backup_target.exists() {
                    let _ = std::fs::copy(&p, backup_target);
                }
            }
            let target = to_dir.join(entry.file_name());
            if target.exists() {
                report.skipped_existing_configs += 1;
                report.manual_review_paths.push(target);
            } else {
                if !dry_run {
                    std::fs::copy(&p, &target)?;
                }
                report.copied_configs += 1;
            }
        }
    }
    if created_backup {
        report.backup_dir = Some(backup_dir);
    }
    Ok(())
}

fn migrate_memory_db(
    from_dir: &Path,
    to_dir: &Path,
    dry_run: bool,
    report: &mut MigrateReport,
) -> Result<(), MigrateError> {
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
        let dst_db_path = to_dir.join("db/memory.sqlite");
        if dst_db_path.exists() {
            report.manual_review_paths.push(dst_db_path);
        } else if !dry_run {
            if let Some(parent) = dst_db_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&db_path, &dst_db_path)?;
            let dst = MemoryDatabase::open(&dst_db_path)?;
            let _ = dst.list_active(1)?;
        }
    }
    Ok(())
}

fn migrate_remaining_entries(
    from_dir: &Path,
    to_dir: &Path,
    dry_run: bool,
    report: &mut MigrateReport,
) -> Result<(), MigrateError> {
    for entry in std::fs::read_dir(from_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "config"
                | "traces"
                | "sessions"
                | "db"
                | "memory.sqlite"
                | "backup-pre-her"
                | "backup-pre-aanya"
                | ".migrated-from-fam"
                | ".migrated-from-aanya"
                | ".migrated-from-legacy"
        ) {
            continue;
        }
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "toml") {
            continue;
        }
        let target = to_dir.join(&name);
        if path.is_dir() {
            copy_dir_non_destructive(&path, &target, dry_run, true, report, false)?;
        } else if path.is_file() {
            if target.exists() {
                report.manual_review_paths.push(target);
            } else {
                if !dry_run {
                    std::fs::copy(&path, &target)?;
                }
                report.copied_other_files += 1;
            }
        }
    }
    Ok(())
}

/// Imports configs, traces, sessions, and SQLite memory DB from `from_dir` to `to_dir`.
///
/// - Idempotent and supports `dry_run`.
/// - Preserves source configuration and writes a backup copy to `from_dir/backup-pre-her`.
/// - Never overwrites existing files in `to_dir` (records conflicts in `manual_review_paths`).
/// - Validates migrated TOML configs and verifies SQLite memory DB readability.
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

    migrate_top_level_tomls(from_dir, to_dir, dry_run, &mut report)?;
    copy_dir_non_destructive(
        &from_dir.join("config"),
        &to_dir.join("config"),
        dry_run,
        true,
        &mut report,
        true,
    )?;

    let mut trace_sub = MigrateReport::default();
    copy_dir_non_destructive(
        &from_dir.join("traces"),
        &to_dir.join("traces"),
        dry_run,
        false,
        &mut trace_sub,
        false,
    )?;
    report.copied_traces = trace_sub.copied_other_files;

    let mut sess_sub = MigrateReport::default();
    copy_dir_non_destructive(
        &from_dir.join("sessions"),
        &to_dir.join("sessions"),
        dry_run,
        false,
        &mut sess_sub,
        false,
    )?;
    report.copied_sessions = sess_sub.copied_other_files;

    migrate_memory_db(from_dir, to_dir, dry_run, &mut report)?;
    migrate_remaining_entries(from_dir, to_dir, dry_run, &mut report)?;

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

/// Performs a one-time non-destructive migration from `legacy_dir` (`~/.aanya`, `~/.fam`, or XDG
/// `aanya` dir) to `target_dir` (`~/.her` or XDG `her` dir) without overwriting existing HER
/// files.
pub fn ensure_migrated_home(
    legacy_dir: &Path,
    target_dir: &Path,
) -> Result<Option<MigrateReport>, MigrateError> {
    let marker = target_dir.join(".migrated-from-legacy");
    let legacy_marker = target_dir.join(".migrated-from-fam");
    if marker.exists() || legacy_marker.exists() || !legacy_dir.is_dir() {
        return Ok(None);
    }
    let report = migrate_legacy_home(legacy_dir, target_dir, false)?;
    std::fs::write(marker, format!("migrated from {}\n", legacy_dir.display()))?;
    Ok(Some(report))
}

/// Returns candidate `(label, legacy_dir, target_dir)` pairs for home and XDG directories.
#[must_use]
pub fn legacy_directory_pairs(
    home: &Path,
    xdg_config_home: Option<&Path>,
    xdg_data_home: Option<&Path>,
    xdg_cache_home: Option<&Path>,
) -> Vec<(String, PathBuf, PathBuf)> {
    let her_home = home.join(".her");
    let mut pairs = Vec::new();
    if home.join(".aanya").is_dir() {
        pairs.push(("home-aanya".to_owned(), home.join(".aanya"), her_home));
    } else if home.join(".fam").is_dir() {
        pairs.push(("home-fam".to_owned(), home.join(".fam"), her_home));
    }

    let cfg_base = xdg_config_home.map_or_else(|| home.join(".config"), Path::to_path_buf);
    pairs.push((
        "xdg-config".to_owned(),
        cfg_base.join("aanya"),
        cfg_base.join("her"),
    ));

    let data_base = xdg_data_home.map_or_else(|| home.join(".local/share"), Path::to_path_buf);
    pairs.push((
        "xdg-data".to_owned(),
        data_base.join("aanya"),
        data_base.join("her"),
    ));

    let cache_base = xdg_cache_home.map_or_else(|| home.join(".cache"), Path::to_path_buf);
    pairs.push((
        "xdg-cache".to_owned(),
        cache_base.join("aanya"),
        cache_base.join("her"),
    ));

    pairs
}

/// Migrates all detected legacy home (`~/.aanya`/`~/.fam`) and XDG (`~/.config/aanya`,
/// `~/.local/share/aanya`, `~/.cache/aanya`) directories safely to HER equivalents.
pub fn migrate_all_legacy_dirs(
    home: &Path,
    xdg_config_home: Option<&Path>,
    xdg_data_home: Option<&Path>,
    xdg_cache_home: Option<&Path>,
    dry_run: bool,
) -> Result<Vec<XdgMigrateEntry>, MigrateError> {
    let mut entries = Vec::new();
    for (label, from, to) in
        legacy_directory_pairs(home, xdg_config_home, xdg_data_home, xdg_cache_home)
    {
        if !from.is_dir() {
            continue;
        }
        let report = migrate_legacy_home(&from, &to, dry_run)?;
        if !dry_run {
            let marker = to.join(".migrated-from-legacy");
            if !marker.exists() {
                std::fs::write(marker, format!("migrated from {}\n", from.display()))?;
            }
        }
        entries.push(XdgMigrateEntry {
            label,
            from,
            to,
            report,
        });
    }
    Ok(entries)
}

/// Idempotent startup helper that migrates detected legacy and XDG directories once.
pub fn ensure_all_migrated_dirs(
    home: &Path,
    xdg_config_home: Option<&Path>,
    xdg_data_home: Option<&Path>,
    xdg_cache_home: Option<&Path>,
) -> Result<Vec<XdgMigrateEntry>, MigrateError> {
    let mut entries = Vec::new();
    for (label, from, to) in
        legacy_directory_pairs(home, xdg_config_home, xdg_data_home, xdg_cache_home)
    {
        if let Some(report) = ensure_migrated_home(&from, &to)? {
            entries.push(XdgMigrateEntry {
                label,
                from,
                to,
                report,
            });
        }
    }
    Ok(entries)
}
