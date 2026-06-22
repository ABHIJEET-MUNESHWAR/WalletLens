//! A timeout combinator over any future.

use std::future::Future;
use std::time::Duration;

/// Returned when an operation exceeds its deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeoutError;

impl std::fmt::Display for TimeoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("operation timed out")
    }
}

impl std::error::Error for TimeoutError {}

/// Run `fut`, failing with [`TimeoutError`] if it does not complete in `dur`.
///
/// # Errors
/// Returns [`TimeoutError`] when the deadline elapses first.
pub async fn with_timeout<F: Future>(dur: Duration, fut: F) -> Result<F::Output, TimeoutError> {
    match tokio::time::timeout(dur, fut).await {
        Ok(out) => Ok(out),
        Err(_) => Err(TimeoutError),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn completes_within_deadline() {
        let r = with_timeout(Duration::from_secs(1), async { 42 }).await;
        assert_eq!(r, Ok(42));
    }

    #[tokio::test(start_paused = true)]
    async fn elapses_past_deadline() {
        let r = with_timeout(Duration::from_millis(10), async {
            tokio::time::sleep(Duration::from_secs(60)).await;
            1
        })
        .await;
        assert_eq!(r, Err(TimeoutError));
    }

    #[test]
    fn timeout_error_displays() {
        assert_eq!(TimeoutError.to_string(), "operation timed out");
    }
}
