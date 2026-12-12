//! Disk-backed blob store for offloading large tool outputs (`R-P2-04`).

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BlobError {
    #[error("blob I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("blob handle not found: {0}")]
    NotFound(String),
    #[error("invalid grep regex: {0}")]
    InvalidRegex(#[from] regex::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobMetadata {
    pub handle: String,
    pub lines: usize,
    pub bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobReadResult {
    pub content: String,
    pub lines: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobGrepResult {
    pub matches: Vec<String>,
    pub count: usize,
}

pub struct BlobStore {
    dir: PathBuf,
    offload_threshold_bytes: usize,
}

impl BlobStore {
    pub fn new(dir: impl AsRef<Path>, offload_threshold_bytes: usize) -> Self {
        Self {
            dir: dir.as_ref().to_path_buf(),
            offload_threshold_bytes,
        }
    }

    pub fn should_offload(&self, content: &str) -> bool {
        content.len() > self.offload_threshold_bytes
    }

    pub fn store(&self, content: &str) -> Result<BlobMetadata, BlobError> {
        std::fs::create_dir_all(&self.dir)?;
        let mut hasher = Sha256::new();
        hasher.update(content.as_bytes());
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(12);
        for b in digest.iter().take(6) {
            let _ = std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}"));
        }
        let handle = format!("blob_{hex}");
        let path = self.dir.join(format!("{handle}.txt"));
        std::fs::write(&path, content)?;
        Ok(BlobMetadata {
            handle,
            lines: content.lines().count(),
            bytes: content.len(),
        })
    }

    pub fn read(
        &self,
        handle: &str,
        start_line: usize,
        end_line: Option<usize>,
    ) -> Result<BlobReadResult, BlobError> {
        if !handle.starts_with("blob_")
            || handle.contains('/')
            || handle.contains('\\')
            || handle.contains("..")
        {
            return Err(BlobError::NotFound(handle.to_owned()));
        }
        let path = self.dir.join(format!("{handle}.txt"));
        if !path.is_file() {
            return Err(BlobError::NotFound(handle.to_owned()));
        }
        let raw = std::fs::read_to_string(&path)?;
        let all_lines: Vec<&str> = raw.lines().collect();
        let total = all_lines.len();
        let start_idx = start_line.saturating_sub(1).min(total);
        let end_idx = end_line.unwrap_or(total).min(total);
        let slice = if start_idx <= end_idx {
            all_lines.get(start_idx..end_idx).unwrap_or(&[])
        } else {
            &[]
        };
        Ok(BlobReadResult {
            content: slice.join("\n"),
            lines: total,
            truncated: end_idx < total,
        })
    }

    pub fn grep(
        &self,
        handle: &str,
        pattern: &str,
        max_matches: usize,
    ) -> Result<BlobGrepResult, BlobError> {
        if !handle.starts_with("blob_")
            || handle.contains('/')
            || handle.contains('\\')
            || handle.contains("..")
        {
            return Err(BlobError::NotFound(handle.to_owned()));
        }
        let path = self.dir.join(format!("{handle}.txt"));
        if !path.is_file() {
            return Err(BlobError::NotFound(handle.to_owned()));
        }
        let re = Regex::new(pattern)?;
        let raw = std::fs::read_to_string(&path)?;
        let mut matches = Vec::new();
        for (idx, line) in raw.lines().enumerate() {
            if re.is_match(line) {
                matches.push(format!("{}:{line}", idx + 1));
                if matches.len() >= max_matches {
                    break;
                }
            }
        }
        let count = matches.len();
        Ok(BlobGrepResult { matches, count })
    }
}
