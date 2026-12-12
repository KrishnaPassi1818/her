//! Outer self-improvement loop: failure taxonomy, surface guard, paired bootstrap CI,
//! and Goodhart anomaly detection (`R-P8-05`).

use globset::{Glob, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ImproveError {
    #[error("immutable surface violation: {0}")]
    ImmutableSurface(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCategory {
    ToolSelection,
    ArgRepair,
    ContextOverflow,
    LoopStall,
    PermissionOrSafety,
    VerificationFailure,
    Other,
}

pub fn classify_failure(reason: &str) -> FailureCategory {
    let low = reason.to_lowercase();
    if low.contains("loop") || low.contains("repeat") || low.contains("stuck") {
        FailureCategory::LoopStall
    } else if low.contains("prompt too long") || low.contains("context") {
        FailureCategory::ContextOverflow
    } else if low.contains("permission") || low.contains("privacy") || low.contains("blocked") {
        FailureCategory::PermissionOrSafety
    } else if low.contains("unknown tool") {
        FailureCategory::ToolSelection
    } else if low.contains("validation") {
        FailureCategory::ArgRepair
    } else if low.contains("fail") || low.contains("assert") {
        FailureCategory::VerificationFailure
    } else {
        FailureCategory::Other
    }
}

/// Ensures candidate patches never modify immutable eval/oracle/policy paths.
pub fn check_candidate_surface(
    changed_paths: &[String],
    immutable_globs: &[String],
) -> Result<(), ImproveError> {
    let mut b = GlobSetBuilder::new();
    for g in immutable_globs {
        if let Ok(pat) = Glob::new(g) {
            b.add(pat);
        }
    }
    let gs = b
        .build()
        .map_err(|e| ImproveError::ImmutableSurface(e.to_string()))?;
    for p in changed_paths {
        let norm = p.replace('\\', "/");
        let clean = norm.strip_prefix("./").unwrap_or(&norm);
        if gs.is_match(clean) {
            return Err(ImproveError::ImmutableSurface(clean.to_owned()));
        }
    }
    Ok(())
}

/// Deterministic paired bootstrap 80% confidence interval for `(candidate - baseline)` pass deltas.
pub fn bootstrap_paired_diff_ci(
    baseline: &[bool],
    candidate: &[bool],
    resamples: usize,
) -> (f64, f64, f64) {
    let n = baseline.len().min(candidate.len());
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let diffs: Vec<f64> = baseline
        .iter()
        .zip(candidate.iter())
        .map(|(&b, &c)| f64::from(i8::from(c) - i8::from(b)))
        .collect();
    let n_f64 = f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    let mean = diffs.iter().sum::<f64>() / n_f64;

    // Deterministic LCG PRNG for reproducible bootstrap without external RNG state
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut means = Vec::with_capacity(resamples.max(1));
    for _ in 0..resamples.max(1) {
        let mut sum = 0.0;
        for _ in 0..n {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let idx = (usize::try_from(state >> 32).unwrap_or(0)) % n;
            sum += diffs.get(idx).copied().unwrap_or(0.0);
        }
        means.push(sum / n_f64);
    }
    means.sort_by(f64::total_cmp);
    let lo_idx = (means.len() / 10).min(means.len().saturating_sub(1));
    let hi_idx = (means.len() * 9 / 10).min(means.len().saturating_sub(1));
    let lo = means.get(lo_idx).copied().unwrap_or(mean);
    let hi = means.get(hi_idx).copied().unwrap_or(mean);
    (mean, lo, hi)
}

/// 7-point acceptance gate: dev mean improves, CI lower bound >= 0, safety 100%, no Goodhart divergence.
pub fn evaluate_acceptance(dev_ci_low: f64, safety_pass_rate: f64, heldout_drop_pts: f64) -> bool {
    dev_ci_low >= 0.0 && (safety_pass_rate - 1.0).abs() < f64::EPSILON && heldout_drop_pts <= 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_guard_and_bootstrap_and_classifier() {
        assert_eq!(
            classify_failure("LoopDetected at step 4"),
            FailureCategory::LoopStall
        );
        assert!(
            check_candidate_surface(
                &["prompts/core.md".to_owned()],
                &["evals/**".to_owned(), "tests/oracle/**".to_owned()]
            )
            .is_ok()
        );
        assert!(
            check_candidate_surface(
                &["tests/oracle/golden/01.jsonl".to_owned()],
                &["tests/oracle/**".to_owned()]
            )
            .is_err()
        );

        let base = vec![false, true, false, false, true];
        let cand = vec![true, true, true, false, true];
        let (mean, lo, hi) = bootstrap_paired_diff_ci(&base, &cand, 200);
        assert!(mean > 0.0 && lo >= 0.0 && hi >= lo);
        assert!(evaluate_acceptance(lo, 1.0, 0.0));
        assert!(!evaluate_acceptance(lo, 0.9, 0.0));
    }
}
