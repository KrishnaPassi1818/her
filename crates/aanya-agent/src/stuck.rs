//! Loop/stuck detection and per-role sampling profiles (`R-P6-06`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SamplingProfile {
    pub temperature: f64,
    pub seed: u64,
}

pub fn sampling_profile_for_role(role: &str) -> SamplingProfile {
    match role {
        "coder" => SamplingProfile {
            temperature: 0.1,
            seed: 42,
        },
        "router" | "compactor" | "judge" => SamplingProfile {
            temperature: 0.0,
            seed: 42,
        },
        _ => SamplingProfile {
            temperature: 0.15,
            seed: 42,
        },
    }
}

#[derive(Debug, Default)]
pub struct StuckDetector {
    recent_signatures: Vec<String>,
    consecutive_errors: usize,
    repetition_threshold: usize,
}

impl StuckDetector {
    pub fn new(repetition_threshold: usize) -> Self {
        Self {
            recent_signatures: Vec::new(),
            consecutive_errors: 0,
            repetition_threshold: repetition_threshold.max(2),
        }
    }

    /// Records a tool call signature; returns `true` if identical call repeated >= threshold
    /// or an alternating 2-step oscillation (`A -> B -> A -> B`) is detected.
    pub fn record_call(&mut self, signature: impl Into<String>) -> bool {
        let sig = signature.into();
        let count = self
            .recent_signatures
            .iter()
            .rev()
            .take_while(|s| *s == &sig)
            .count()
            + 1;
        self.recent_signatures.push(sig);
        if count >= self.repetition_threshold {
            return true;
        }
        let n = self.recent_signatures.len();
        if n >= 4 {
            let a1 = self.recent_signatures.get(n - 1);
            let b1 = self.recent_signatures.get(n - 2);
            let a0 = self.recent_signatures.get(n - 3);
            let b0 = self.recent_signatures.get(n - 4);
            if a1 == a0 && b1 == b0 && a1 != b1 {
                return true;
            }
        }
        false
    }

    pub fn record_result(&mut self, is_error: bool) -> usize {
        if is_error {
            self.consecutive_errors += 1;
        } else {
            self.consecutive_errors = 0;
        }
        self.consecutive_errors
    }
}
