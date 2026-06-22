//! A token-bucket rate limiter over an injectable [`Clock`].

use parking_lot::Mutex;

use crate::clock::{Clock, SystemClock};

/// A token-bucket limiter: `capacity` tokens, refilled at `refill_per_sec`.
pub struct RateLimiter<C: Clock = SystemClock> {
    clock: C,
    state: Mutex<Bucket>,
    capacity: f64,
    refill_per_sec: f64,
}

struct Bucket {
    tokens: f64,
    last_refill: chrono::DateTime<chrono::Utc>,
}

impl<C: Clock> RateLimiter<C> {
    /// Create a limiter starting full.
    #[must_use]
    pub fn new(capacity: u32, refill_per_sec: f64, clock: C) -> Self {
        let now = clock.now();
        Self {
            clock,
            state: Mutex::new(Bucket {
                tokens: f64::from(capacity),
                last_refill: now,
            }),
            capacity: f64::from(capacity),
            refill_per_sec,
        }
    }

    /// Try to take a single token. Returns true if one was available.
    pub fn try_acquire(&self) -> bool {
        self.try_acquire_n(1.0)
    }

    /// Try to take `n` tokens.
    pub fn try_acquire_n(&self, n: f64) -> bool {
        let mut bucket = self.state.lock();
        let now = self.clock.now();
        let elapsed = (now - bucket.last_refill).num_milliseconds().max(0) as f64 / 1000.0;
        bucket.tokens = (bucket.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        bucket.last_refill = now;
        if bucket.tokens >= n {
            bucket.tokens -= n;
            true
        } else {
            false
        }
    }

    /// The currently available token count (after a refill).
    pub fn available(&self) -> f64 {
        let mut bucket = self.state.lock();
        let now = self.clock.now();
        let elapsed = (now - bucket.last_refill).num_milliseconds().max(0) as f64 / 1000.0;
        bucket.tokens = (bucket.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        bucket.last_refill = now;
        bucket.tokens
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;
    use chrono::{Duration, Utc};

    #[test]
    fn drains_then_refills() {
        let clock = ManualClock::new(Utc::now());
        let limiter = RateLimiter::new(2, 1.0, clock.clone());
        assert!(limiter.try_acquire());
        assert!(limiter.try_acquire());
        assert!(!limiter.try_acquire());
        clock.advance(Duration::seconds(1));
        assert!(limiter.try_acquire());
    }

    #[test]
    fn caps_at_capacity() {
        let clock = ManualClock::new(Utc::now());
        let limiter = RateLimiter::new(5, 100.0, clock.clone());
        clock.advance(Duration::seconds(10));
        assert!((limiter.available() - 5.0).abs() < f64::EPSILON);
    }
}
