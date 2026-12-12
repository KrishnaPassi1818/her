//! Local model scheduler (`R-P2-03`): single resident GPU mutex, CPU bypass, and OOM `num_ctx` step-down.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::Mutex as AsyncMutex;

const CTX_LADDER: [u32; 4] = [8192, 6144, 4096, 2048];

/// Schedules local GPU vs CPU model calls and tracks per-model `num_ctx` step-downs on OOM.
pub struct ModelScheduler {
    gpu_lock: Arc<AsyncMutex<()>>,
    ctx_overrides: Mutex<HashMap<String, u32>>,
}

impl Default for ModelScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelScheduler {
    pub fn new() -> Self {
        Self {
            gpu_lock: Arc::new(AsyncMutex::new(())),
            ctx_overrides: Mutex::new(HashMap::new()),
        }
    }

    /// Acquires the GPU execution lock only when `is_gpu` is true (CPU router/compactor bypass).
    pub async fn acquire_gpu_if_needed(
        &self,
        is_gpu: bool,
    ) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        if is_gpu {
            Some(self.gpu_lock.lock().await)
        } else {
            None
        }
    }

    /// Returns the effective `num_ctx` for `model`, defaulting to `configured_ctx`.
    pub fn effective_num_ctx(&self, model: &str, configured_ctx: u32) -> u32 {
        self.ctx_overrides
            .lock()
            .ok()
            .and_then(|m| m.get(model).copied())
            .unwrap_or(configured_ctx)
    }

    /// Steps down `num_ctx` along `[8192 -> 6144 -> 4096 -> 2048]` after an OOM/context error.
    pub fn step_down_num_ctx(&self, model: &str, current_ctx: u32) -> Option<u32> {
        let next = CTX_LADDER.iter().copied().find(|&c| c < current_ctx)?;
        if let Ok(mut guard) = self.ctx_overrides.lock() {
            guard.insert(model.to_owned(), next);
        }
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cpu_bypasses_gpu_lock_and_oom_steps_down_ctx() {
        let sched = ModelScheduler::new();
        let _gpu = sched.acquire_gpu_if_needed(true).await;
        // CPU call does not deadlock while GPU lock is held
        let cpu_guard = sched.acquire_gpu_if_needed(false).await;
        assert!(cpu_guard.is_none());

        assert_eq!(sched.effective_num_ctx("qwen3.5:4b", 8192), 8192);
        assert_eq!(sched.step_down_num_ctx("qwen3.5:4b", 8192), Some(6144));
        assert_eq!(sched.effective_num_ctx("qwen3.5:4b", 8192), 6144);
        assert_eq!(sched.step_down_num_ctx("qwen3.5:4b", 2048), None);
    }
}
