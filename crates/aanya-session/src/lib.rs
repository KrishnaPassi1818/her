//! Session persistence, per-turn file checkpoints, atomic restore, and `/rewind` (`R-P3-04`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("session I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("no checkpoints available to rewind")]
    NoCheckpoints,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileSnapshot {
    path: PathBuf,
    previous_bytes: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnCheckpoint {
    pub turn: u64,
    snapshots: BTreeMap<PathBuf, FileSnapshot>,
}

/// Manages per-turn pre-write backups so `/rewind` / `/undo` atomically restores files.
#[derive(Debug, Default)]
pub struct CheckpointManager {
    stack: Vec<TurnCheckpoint>,
    storage_dir: Option<PathBuf>,
}

impl CheckpointManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens a disk-backed checkpoint store under `dir`, surviving process restarts.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, SessionError> {
        let storage_dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&storage_dir)?;
        let manifest_path = storage_dir.join("checkpoints.json");
        let stack = if manifest_path.is_file() {
            let raw = std::fs::read_to_string(&manifest_path)?;
            if raw.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str::<Vec<TurnCheckpoint>>(&raw).map_err(std::io::Error::other)?
            }
        } else {
            Vec::new()
        };
        Ok(Self {
            stack,
            storage_dir: Some(storage_dir),
        })
    }

    fn flush(&self) -> Result<(), SessionError> {
        let Some(dir) = &self.storage_dir else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let manifest_path = dir.join("checkpoints.json");
        let tmp_path = dir.join("checkpoints.json.tmp");
        let encoded = serde_json::to_vec(&self.stack).map_err(std::io::Error::other)?;
        std::fs::write(&tmp_path, encoded)?;
        std::fs::rename(&tmp_path, &manifest_path)?;
        Ok(())
    }

    pub fn begin_turn(&mut self, turn: u64) {
        self.stack.push(TurnCheckpoint {
            turn,
            snapshots: BTreeMap::new(),
        });
    }

    /// Records the pre-write state of `path` once per turn (idempotent within a turn).
    pub fn snapshot_before_write(&mut self, path: &Path) -> Result<(), SessionError> {
        if self.stack.is_empty() {
            self.begin_turn(1);
        }
        let mut inserted = false;
        if let Some(current) = self.stack.last_mut() {
            let key = path.to_path_buf();
            if !current.snapshots.contains_key(&key) {
                let previous_bytes = if path.is_file() {
                    Some(std::fs::read(path)?)
                } else {
                    None
                };
                current.snapshots.insert(
                    key.clone(),
                    FileSnapshot {
                        path: key,
                        previous_bytes,
                    },
                );
                inserted = true;
            }
        }
        if inserted {
            self.flush()?;
        }
        Ok(())
    }

    /// Restores the most recent non-empty turn's snapshots atomically and returns modified paths.
    pub fn rewind_last(&mut self) -> Result<Vec<PathBuf>, SessionError> {
        let cp = loop {
            match self.stack.pop() {
                Some(c) if c.snapshots.is_empty() => {}
                Some(c) => break c,
                None => {
                    self.flush()?;
                    return Err(SessionError::NoCheckpoints);
                }
            }
        };
        let mut restored = Vec::new();
        for (_, snap) in cp.snapshots {
            match snap.previous_bytes {
                Some(bytes) => {
                    if let Some(parent) = snap.path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    let tmp_path = snap.path.with_extension("aanya_tmp");
                    std::fs::write(&tmp_path, bytes)?;
                    std::fs::rename(&tmp_path, &snap.path)?;
                }
                None => {
                    if snap.path.exists() {
                        std::fs::remove_file(&snap.path)?;
                    }
                }
            }
            restored.push(snap.path);
        }
        self.flush()?;
        Ok(restored)
    }

    pub fn len(&self) -> usize {
        self.stack.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }
}

/// Append-only session journal for crash recovery and `fam --resume` (`R-P7-03`).
pub struct SessionJournal {
    path: PathBuf,
}

impl SessionJournal {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SessionError> {
        let p = path.as_ref().to_path_buf();
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(Self { path: p })
    }

    pub fn append(&self, msg: &aanya_types::Message) -> Result<(), SessionError> {
        use std::io::Write;
        let line = serde_json::to_string(msg).map_err(std::io::Error::other)?;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(f, "{line}")?;
        Ok(())
    }

    pub fn load(&self) -> Result<Vec<aanya_types::Message>, SessionError> {
        use std::io::{BufRead, BufReader};
        if !self.path.is_file() {
            return Ok(Vec::new());
        }
        let file = std::fs::File::open(&self.path)?;
        let mut out = Vec::new();
        for line in BufReader::new(file).lines() {
            let line = line?;
            if let Ok(msg) = serde_json::from_str::<aanya_types::Message>(line.trim()) {
                out.push(msg);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_and_rewind_restores_modified_and_deletes_new_files() {
        let Ok(tmp) = tempfile::tempdir() else {
            return;
        };
        let existing = tmp.path().join("a.txt");
        let created = tmp.path().join("b.txt");
        let _ = std::fs::write(&existing, b"original");

        let mut mgr = CheckpointManager::new();
        mgr.begin_turn(1);
        assert!(mgr.snapshot_before_write(&existing).is_ok());
        assert!(mgr.snapshot_before_write(&created).is_ok());

        let _ = std::fs::write(&existing, b"mutated");
        let _ = std::fs::write(&created, b"new file");

        let restored = mgr.rewind_last();
        assert!(restored.is_ok());
        assert_eq!(
            std::fs::read_to_string(&existing).unwrap_or_default(),
            "original"
        );
        assert!(!created.exists());
    }
}
