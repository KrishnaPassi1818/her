//! Schema-compatible SQLite WAL memory store (`R-P2-05`).

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MemoryError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("embedding model mismatch: index uses '{stored}', refusing to mix with '{incoming}'")]
    EmbeddingModelMismatch { stored: String, incoming: String },
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryItem {
    pub id: String,
    pub kind: String,
    pub text: String,
    pub tags: Vec<String>,
    pub scope: String,
    pub importance: f64,
    pub privacy: String,
    pub source: String,
    pub created_at: i64,
    pub last_used_at: i64,
    pub use_count: i64,
    pub superseded_by: Option<String>,
}

#[derive(Debug)]
pub struct MemoryDatabase {
    conn: Connection,
}

impl MemoryDatabase {
    pub fn open(path: &Path) -> Result<Self, MemoryError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        let db = Self { conn };
        db.run_migrations()?;
        Ok(db)
    }

    pub fn open_read_only(path: &Path) -> Result<Self, MemoryError> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, MemoryError> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.run_migrations()?;
        Ok(db)
    }

    fn run_migrations(&self) -> Result<(), MemoryError> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS schema_migrations (
              version INTEGER PRIMARY KEY,
              applied_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS memory (
              id TEXT PRIMARY KEY,
              kind TEXT CHECK(kind IN ('semantic','episodic')),
              text TEXT NOT NULL,
              tags TEXT,
              scope TEXT,
              importance REAL DEFAULT 0.5,
              privacy TEXT DEFAULT 'normal',
              source TEXT,
              created_at INTEGER,
              last_used_at INTEGER,
              use_count INTEGER DEFAULT 0,
              superseded_by TEXT
            );
            CREATE TABLE IF NOT EXISTS sessions (
              id TEXT PRIMARY KEY,
              project TEXT,
              started_at INTEGER,
              summary TEXT,
              model_stats TEXT
            );
            CREATE TABLE IF NOT EXISTS memory_embeddings (
              id TEXT PRIMARY KEY,
              embedding BLOB
            );
            CREATE TABLE IF NOT EXISTS memory_meta (
              key TEXT PRIMARY KEY,
              value TEXT NOT NULL
            );
            INSERT OR IGNORE INTO memory_meta (key, value) VALUES ('embedding_model', 'nomic-embed-text');
            ",
        )?;
        Ok(())
    }

    pub fn embedding_model(&self) -> Result<Option<String>, MemoryError> {
        let val: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM memory_meta WHERE key = 'embedding_model'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(val)
    }

    pub fn assert_embedding_model(&self, model: &str) -> Result<(), MemoryError> {
        let clean = model.strip_prefix("ollama:").unwrap_or(model);
        if let Some(stored) = self.embedding_model()?
            && stored != clean
        {
            return Err(MemoryError::EmbeddingModelMismatch {
                stored,
                incoming: clean.to_owned(),
            });
        }
        Ok(())
    }

    pub fn insert_memory(
        &self,
        item: &MemoryItem,
        embedding: Option<&[f32]>,
    ) -> Result<(), MemoryError> {
        let tags_json = serde_json::to_string(&item.tags)?;
        self.conn.execute(
            "INSERT OR REPLACE INTO memory (
               id, kind, text, tags, scope, importance, privacy, source,
               created_at, last_used_at, use_count, superseded_by
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                item.id,
                item.kind,
                item.text,
                tags_json,
                item.scope,
                item.importance,
                item.privacy,
                item.source,
                item.created_at,
                item.last_used_at,
                item.use_count,
                item.superseded_by,
            ],
        )?;
        if let Some(vec) = embedding {
            let mut bytes = Vec::with_capacity(vec.len() * 4);
            for &f in vec {
                bytes.extend_from_slice(&f.to_le_bytes());
            }
            self.conn.execute(
                "INSERT OR REPLACE INTO memory_embeddings (id, embedding) VALUES (?1, ?2)",
                params![item.id, bytes],
            )?;
        }
        Ok(())
    }

    pub fn list_active(&self, limit: usize) -> Result<Vec<MemoryItem>, MemoryError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, text, tags, scope, importance, privacy, source,
                    created_at, last_used_at, use_count, superseded_by
             FROM memory
             WHERE superseded_by IS NULL
             ORDER BY importance DESC, last_used_at DESC
             LIMIT ?1",
        )?;
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map([limit_i64], |row| {
            let tags_raw: Option<String> = row.get(3)?;
            let tags: Vec<String> = tags_raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            Ok(MemoryItem {
                id: row.get(0)?,
                kind: row.get(1)?,
                text: row.get(2)?,
                tags,
                scope: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                importance: row.get(5)?,
                privacy: row
                    .get::<_, Option<String>>(6)?
                    .unwrap_or_else(|| "normal".to_owned()),
                source: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                created_at: row.get(8)?,
                last_used_at: row.get(9)?,
                use_count: row.get(10)?,
                superseded_by: row.get(11)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn search_text(&self, query: &str, limit: usize) -> Result<Vec<MemoryItem>, MemoryError> {
        let pattern = format!("%{query}%");
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, text, tags, scope, importance, privacy, source,
                    created_at, last_used_at, use_count, superseded_by
             FROM memory
             WHERE superseded_by IS NULL AND text LIKE ?1
             ORDER BY importance DESC
             LIMIT ?2",
        )?;
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![pattern, limit_i64], |row| {
            let tags_raw: Option<String> = row.get(3)?;
            let tags: Vec<String> = tags_raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            Ok(MemoryItem {
                id: row.get(0)?,
                kind: row.get(1)?,
                text: row.get(2)?,
                tags,
                scope: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                importance: row.get(5)?,
                privacy: row
                    .get::<_, Option<String>>(6)?
                    .unwrap_or_else(|| "normal".to_owned()),
                source: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                created_at: row.get(8)?,
                last_used_at: row.get(9)?,
                use_count: row.get(10)?,
                superseded_by: row.get(11)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }
}
