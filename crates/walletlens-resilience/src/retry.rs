//! Bounded retry with exponential backoff and equal jitter.
//!
//! Jitter is derived from the system clock's nanoseconds (no `rand`
//! dependency), which is sufficient to de-correlate concurrent retriers.

use std::future::Future;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Retry configuration.
#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    /// Total attempts, including the first (>= 1).
    pub max_attempts: u32,
    /// Delay before the first retry.
    pub base_delay: Duration,
    /// Upper bound on any single delay.
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay: Duration::from_millis(50),
            max_delay: Duration::from_secs(2),
        }
    }
}

impl RetryPolicy {
    /// The (jittered) delay before the retry following `attempt` (0-based).
    #[must_use]
    pub fn delay_for(&self, attempt: u32) -> Duration {
        let exp = self.base_delay.saturating_mul(1u32 << attempt.min(16));
        let capped = exp.min(self.max_delay);
        // Equal jitter: half fixed, half random in [0, half].
        let half = capped / 2;
        let jitter = pseudo_random_fraction().mul_f64(half.as_secs_f64());
        half + jitter
    }
}

fn pseudo_random_fraction() -> Duration {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    // Map nanos into [0, 1) seconds-equivalent fraction.
    Duration::from_secs_f64(f64::from(nanos % 1_000_000) / 1_000_000.0)
}

/// Retry `op` while `retryable` returns true for the error, up to the policy's
/// attempt budget, sleeping the policy's backoff between tries.
///
/// # Errors
/// Returns the last error once attempts are exhausted or the error is terminal.
pub async fn retry_if<T, E, F, Fut, P>(
    policy: &RetryPolicy,
    mut op: F,
    retryable: P,
) -> Result<T, E>
where
    F: FnMut(u32) -> Fut,
    Fut: Future<Output = Result<T, E>>,
    P: Fn(&E) -> bool,
{
    let attempts = policy.max_attempts.max(1);
    let mut last_err: Option<E> = None;
    for attempt in 0..attempts {
        match op(attempt).await {
            Ok(value) => return Ok(value),
            Err(e) => {
                if attempt + 1 < attempts && retryable(&e) {
                    tokio::time::sleep(policy.delay_for(attempt)).await;
                    last_err = Some(e);
                } else {
                    return Err(e);
                }
            }
        }
    }
    // Unreachable in practice (loop returns), but satisfies the type checker.
    Err(last_err.expect("at least one attempt ran"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    #[test]
    fn delay_is_capped() {
        let p = RetryPolicy {
            max_attempts: 10,
            base_delay: Duration::from_millis(100),
            max_delay: Duration::from_millis(400),
        };
        assert!(p.delay_for(8) <= Duration::from_millis(400));
    }

    #[tokio::test(start_paused = true)]
    async fn succeeds_after_transient_failures() {
        let calls = Arc::new(AtomicU32::new(0));
        let c = calls.clone();
        let policy = RetryPolicy::default();
        let r: Result<u32, &str> = retry_if(
            &policy,
            move |_| {
                let c = c.clone();
                async move {
                    let n = c.fetch_add(1, Ordering::SeqCst);
                    if n < 2 {
                        Err("transient")
                    } else {
                        Ok(n)
                    }
                }
            },
            |_| true,
        )
        .await;
        assert_eq!(r, Ok(2));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn stops_on_terminal_error() {
        let calls = Arc::new(AtomicU32::new(0));
        let c = calls.clone();
        let policy = RetryPolicy::default();
        let r: Result<u32, &str> = retry_if(
            &policy,
            move |_| {
                let c = c.clone();
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Err("terminal")
                }
            },
            |_| false,
        )
        .await;
        assert_eq!(r, Err("terminal"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
