//! SQLite WAL memory store, working memory, and `fam migrate` (`R-P2-05`, `R-P2-06`).

pub mod db;
pub mod migrate;
pub mod working;

pub use db::{MemoryDatabase, MemoryError, MemoryItem};
pub use migrate::{
    MigrateError, MigrateReport, ensure_migrated_home, migrate_fam_home, migrate_legacy_home,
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

    #[test]
    fn migrate_round_trip_on_oracle_data() {
        let oracle_data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/data");
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };

        let dry = migrate_fam_home(&oracle_data, tmp.path(), true);
        assert!(
            matches!(dry, Ok(ref r) if r.dry_run && r.memory_items_verified == 2 && r.copied_configs == 7)
        );

        let live = migrate_fam_home(&oracle_data, tmp.path(), false);
        assert!(matches!(live, Ok(ref r) if !r.dry_run && r.memory_items_verified == 2));
        assert!(tmp.path().join("db/memory.sqlite").is_file());
    }

    #[test]
    fn ensure_migrated_home_migrates_once_and_preserves_legacy_backup() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let legacy = tmp.path().join(".fam");
        let target = tmp.path().join(".aanya");
        assert!(std::fs::create_dir_all(&legacy).is_ok());
        assert!(std::fs::write(legacy.join("default.toml"), "[general]\nmaxSteps = 44\n").is_ok());

        let first = ensure_migrated_home(&legacy, &target);
        assert!(matches!(first, Ok(Some(ref r)) if r.copied_configs == 1));
        assert!(target.join("default.toml").is_file());
        assert!(target.join(".migrated-from-fam").is_file());
        assert!(legacy.join("backup-pre-aanya/default.toml").is_file());
        assert!(legacy.join("default.toml").is_file());

        // Second invocation is a no-op once target exists.
        let second = ensure_migrated_home(&legacy, &target);
        assert!(matches!(second, Ok(None)));
    }
}
