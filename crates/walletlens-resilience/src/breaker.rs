//! A minimal circuit breaker over an injectable [`Clock`].

use parking_lot::Mutex;

use crate::clock::{Clock, SystemClock};

/// The breaker's externally observable state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakerState {
    /// Calls flow normally.
    Closed,
    /// Calls are rejected until the cooldown elapses.
    Open,
    /// A single trial call is allowed to test recovery.
    HalfOpen,
}

impl BreakerState {
    /// A stable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            BreakerState::Closed => "closed",
            BreakerState::Open => "open",
            BreakerState::HalfOpen => "half_open",
        }
    }
}

/// A circuit breaker that opens after `failure_threshold` consecutive failures
/// and recovers after a `cooldown`.
pub struct CircuitBreaker<C: Clock = SystemClock> {
    clock: C,
    state: Mutex<Inner>,
    failure_threshold: u32,
    cooldown: chrono::Duration,
}

struct Inner {
    consecutive_failures: u32,
    opened_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl<C: Clock> CircuitBreaker<C> {
    /// Create a closed breaker.
    #[must_use]
    pub fn new(failure_threshold: u32, cooldown: chrono::Duration, clock: C) -> Self {
        Self {
            clock,
            state: Mutex::new(Inner {
                consecutive_failures: 0,
                opened_at: None,
            }),
            failure_threshold: failure_threshold.max(1),
            cooldown,
        }
    }

    /// The current state, accounting for cooldown expiry.
    pub fn state(&self) -> BreakerState {
        let mut inner = self.state.lock();
        self.derive_state(&mut inner)
    }

    /// Whether a call should be allowed right now.
    pub fn allows(&self) -> bool {
        !matches!(self.state(), BreakerState::Open)
    }

    /// Record a successful call: resets failures and closes the breaker.
    pub fn on_success(&self) {
        let mut inner = self.state.lock();
        inner.consecutive_failures = 0;
        inner.opened_at = None;
    }

    /// Record a failed call: may trip the breaker open.
    pub fn on_failure(&self) {
        let mut inner = self.state.lock();
        inner.consecutive_failures += 1;
        if inner.consecutive_failures >= self.failure_threshold {
            inner.opened_at = Some(self.clock.now());
        }
    }

    fn derive_state(&self, inner: &mut Inner) -> BreakerState {
        match inner.opened_at {
            None => BreakerState::Closed,
            Some(opened) => {
                if self.clock.now() - opened >= self.cooldown {
                    BreakerState::HalfOpen
                } else {
                    BreakerState::Open
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use chrono::{Duration, Utc};

    #[test]
    fn opens_after_threshold() {
        let clock = ManualClock::new(Utc::now());
        let breaker = CircuitBreaker::new(2, Duration::seconds(30), clock.clone());
        assert_eq!(breaker.state(), BreakerState::Closed);
        breaker.on_failure();
        assert_eq!(breaker.state(), BreakerState::Closed);
        breaker.on_failure();
        assert_eq!(breaker.state(), BreakerState::Open);
        assert!(!breaker.allows());
    }

    #[test]
    fn half_opens_after_cooldown() {
        let clock = ManualClock::new(Utc::now());
        let breaker = CircuitBreaker::new(1, Duration::seconds(10), clock.clone());
        breaker.on_failure();
        assert_eq!(breaker.state(), BreakerState::Open);
        clock.advance(Duration::seconds(11));
        assert_eq!(breaker.state(), BreakerState::HalfOpen);
        breaker.on_success();
        assert_eq!(breaker.state(), BreakerState::Closed);
    }

    #[test]
    fn state_labels() {
        assert_eq!(BreakerState::Closed.label(), "closed");
        assert_eq!(BreakerState::Open.label(), "open");
        assert_eq!(BreakerState::HalfOpen.label(), "half_open");
    }
}
