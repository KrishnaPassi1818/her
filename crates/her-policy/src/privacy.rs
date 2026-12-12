//! Privacy gate and taint tracking (`R-P3-03`).

use globset::{Glob, GlobSet, GlobSetBuilder};
use regex::Regex;

#[derive(Debug, Clone)]
pub struct PrivacyGate {
    local_only_globs: GlobSet,
    secret_regexes: Vec<Regex>,
    fail_closed: bool,
    tainted_reason: Option<String>,
}

impl PrivacyGate {
    pub fn new(
        local_only_paths: &[String],
        secret_patterns: &[String],
        fail_closed: bool,
    ) -> Result<Self, String> {
        let mut builder = GlobSetBuilder::new();
        for pat in local_only_paths {
            let glob = Glob::new(pat).map_err(|e| format!("invalid privacy glob '{pat}': {e}"))?;
            builder.add(glob);
        }
        let local_only_globs = builder
            .build()
            .map_err(|e| format!("failed to build privacy globset: {e}"))?;

        let mut regexes = Vec::with_capacity(secret_patterns.len());
        for pat in secret_patterns {
            let re = Regex::new(pat).map_err(|e| format!("invalid secret regex '{pat}': {e}"))?;
            regexes.push(re);
        }

        Ok(Self {
            local_only_globs,
            secret_regexes: regexes,
            fail_closed,
            tainted_reason: None,
        })
    }

    pub fn taint(&mut self, reason: impl Into<String>) {
        if self.tainted_reason.is_none() {
            self.tainted_reason = Some(reason.into());
        }
    }

    pub fn is_tainted(&self) -> bool {
        self.tainted_reason.is_some()
    }

    pub fn taint_reason(&self) -> Option<&str> {
        self.tainted_reason.as_deref()
    }

    pub fn is_local_only_path(&self, path: &str) -> bool {
        let norm = path.replace('\\', "/");
        let stripped = norm.strip_prefix("./").unwrap_or(&norm);
        self.local_only_globs.is_match(stripped)
    }

    pub fn detect_secrets(&self, text: &str) -> Vec<String> {
        let mut hits = Vec::new();
        for re in &self.secret_regexes {
            for m in re.find_iter(text) {
                hits.push(m.as_str().to_owned());
            }
        }
        hits
    }

    pub fn fail_closed(&self) -> bool {
        self.fail_closed
    }
}
