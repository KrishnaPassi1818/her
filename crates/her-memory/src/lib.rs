//! SQLite WAL memory store, working memory, and `her migrate` (`R-P2-05`, `R-P2-06`).

pub mod db;
pub mod migrate;
pub mod working;

pub use db::{MemoryDatabase, MemoryError, MemoryItem};
pub use migrate::{
    MigrateError, MigrateReport, XdgMigrateEntry, ensure_all_migrated_dirs, ensure_migrated_home,
    legacy_directory_pairs, migrate_all_legacy_dirs, migrate_fam_home, migrate_legacy_home,
};
pub use working::{Scratchpad, TodoItem, TodoManager};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reads_ts_oracle_memory_sqlite_and_enforces_embedding_guard() {
        let oracle_db =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/data/memory.sqlite");
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let copy_db = tmp.path().join("memory.sqlite");
        assert!(std::fs::copy(&oracle_db, &copy_db).is_ok());
        let db = MemoryDatabase::open(&copy_db);
        assert!(db.is_ok(), "failed to open oracle memory.sqlite: {db:?}");
        if let Ok(d) = db {
            let items = d.list_active(10);
            assert!(matches!(items, Ok(ref v) if v.len() == 2));
            assert!(d.assert_embedding_model("ollama:nomic-embed-text").is_ok());
            assert!(d.assert_embedding_model("other-embed-model").is_err());

            let hits = d.search_text("Rust edition 2024", 5);
            assert!(matches!(hits, Ok(ref v) if v.len() == 1));
        }
    }

    fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            let target = dst.join(entry.file_name());
            if path.is_dir() {
                copy_dir_recursive(&path, &target)?;
            } else if path.is_file() {
                std::fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }

    #[test]
    fn migrate_round_trip_on_oracle_data() {
        let oracle_data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/data");
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let src_dir = tmp.path().join("src");
        let dst_dir = tmp.path().join("dst");
        assert!(copy_dir_recursive(&oracle_data, &src_dir).is_ok());

        let dry = migrate_fam_home(&src_dir, &dst_dir, true);
        assert!(
            matches!(dry, Ok(ref r) if r.dry_run && r.memory_items_verified == 2 && r.copied_configs == 7)
        );

        let live = migrate_fam_home(&src_dir, &dst_dir, false);
        assert!(matches!(live, Ok(ref r) if !r.dry_run && r.memory_items_verified == 2));
        assert!(dst_dir.join("db/memory.sqlite").is_file());
    }

    #[test]
    fn ensure_migrated_home_migrates_once_and_preserves_legacy_backup() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let legacy = tmp.path().join(".aanya");
        let target = tmp.path().join(".her");
        assert!(std::fs::create_dir_all(&legacy).is_ok());
        assert!(std::fs::write(legacy.join("default.toml"), "[general]\nmaxSteps = 44\n").is_ok());

        let first = ensure_migrated_home(&legacy, &target);
        assert!(
            matches!(first, Ok(Some(ref r)) if r.copied_configs == 1 && r.validated_configs == 1)
        );
        assert!(target.join("default.toml").is_file());
        assert!(target.join(".migrated-from-legacy").is_file());
        assert!(legacy.join("backup-pre-her/default.toml").is_file());
        assert!(legacy.join("default.toml").is_file());

        // Second invocation is a no-op once migrated marker exists.
        let second = ensure_migrated_home(&legacy, &target);
        assert!(matches!(second, Ok(None)));
    }

    #[test]
    fn migrate_does_not_overwrite_existing_her_config_and_migrates_xdg_dirs() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let home = tmp.path();
        assert!(std::fs::create_dir_all(home.join(".config/aanya")).is_ok());
        assert!(std::fs::create_dir_all(home.join(".config/her")).is_ok());
        assert!(std::fs::create_dir_all(home.join(".local/share/aanya")).is_ok());
        assert!(std::fs::create_dir_all(home.join(".cache/aanya")).is_ok());

        // Existing HER config must NOT be overwritten
        assert!(
            std::fs::write(
                home.join(".config/aanya/default.toml"),
                "[general]\nmaxSteps = 10\n"
            )
            .is_ok()
        );
        assert!(
            std::fs::write(
                home.join(".config/her/default.toml"),
                "[general]\nmaxSteps = 99\n"
            )
            .is_ok()
        );
        assert!(
            std::fs::write(
                home.join(".local/share/aanya/state.json"),
                "{\"ok\":true}\n"
            )
            .is_ok()
        );
        assert!(std::fs::write(home.join(".cache/aanya/models.cache"), "cached\n").is_ok());

        let entries = migrate_all_legacy_dirs(home, None, None, None, false);
        assert!(matches!(entries, Ok(ref v) if v.len() == 3));

        let existing_her_cfg = std::fs::read_to_string(home.join(".config/her/default.toml"));
        assert!(matches!(existing_her_cfg, Ok(ref s) if s.contains("maxSteps = 99")));
        assert!(home.join(".local/share/her/state.json").is_file());
        assert!(home.join(".cache/her/models.cache").is_file());
    }

    #[test]
    fn migrate_rejects_invalid_toml_config() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let legacy = tmp.path().join(".aanya");
        let target = tmp.path().join(".her");
        assert!(std::fs::create_dir_all(&legacy).is_ok());
        assert!(std::fs::write(legacy.join("default.toml"), "broken = [unterminated").is_ok());

        let res = migrate_legacy_home(&legacy, &target, false);
        assert!(matches!(res, Err(MigrateError::InvalidConfig { .. })));
    }
}
