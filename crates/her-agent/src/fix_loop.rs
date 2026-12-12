//! Inner verify-fix loop controller and test-integrity guard (`R-P6-05`).

use globset::{Glob, GlobSetBuilder};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StuckStrategy {
    DiagnoseAndEdit,
    RereadDiff,
    RevertCheckpoint,
    ReplanSubagent,
    StopWithReport,
}

/// Checks if `file_path` matches any protected test/oracle glob (test-integrity guard).
pub fn is_protected_test_path(file_path: &str, protected_globs: &[String]) -> bool {
    let norm = file_path.replace('\\', "/");
    let clean = norm.strip_prefix("./").unwrap_or(&norm);
    let mut b = GlobSetBuilder::new();
    for g in protected_globs {
        if let Ok(pat) = Glob::new(g) {
            b.add(pat);
        }
    }
    b.build().is_ok_and(|gs| gs.is_match(clean))
}

/// Extracts a compact failure digest (<= ~400 tokens) from raw test/build output.
pub fn build_failure_digest(raw: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = raw
        .lines()
        .filter(|l| {
            let low = l.to_lowercase();
            low.contains("fail") || low.contains("error") || low.contains("panicked")
        })
        .take(max_lines)
        .collect();
    if lines.is_empty() {
        raw.lines().take(max_lines).collect::<Vec<_>>().join("\n")
    } else {
        lines.join("\n")
    }
}

#[derive(Debug)]
pub struct FixLoopController {
    pub max_iterations: usize,
    pub iteration: usize,
    pub consecutive_failures: usize,
}

impl FixLoopController {
    pub fn new(max_iterations: usize) -> Self {
        Self {
            max_iterations: max_iterations.max(1),
            iteration: 0,
            consecutive_failures: 0,
        }
    }

    pub fn next_strategy(&mut self, failed: bool) -> StuckStrategy {
        self.iteration += 1;
        if !failed {
            self.consecutive_failures = 0;
            return StuckStrategy::DiagnoseAndEdit;
        }
        self.consecutive_failures += 1;
        if self.iteration >= self.max_iterations {
            return StuckStrategy::StopWithReport;
        }
        match self.consecutive_failures {
            1 => StuckStrategy::DiagnoseAndEdit,
            2 => StuckStrategy::RereadDiff,
            3 => StuckStrategy::RevertCheckpoint,
            4 => StuckStrategy::ReplanSubagent,
            _ => StuckStrategy::StopWithReport,
        }
    }
}
