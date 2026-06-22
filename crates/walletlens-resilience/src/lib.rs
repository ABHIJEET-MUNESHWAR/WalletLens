//! # walletlens-resilience
//!
//! Small, composable resilience primitives used across WalletLens: a [`Clock`]
//! abstraction for deterministic time, a [`with_timeout`] combinator, bounded
//! [`retry_if`] with jittered backoff, a [`CircuitBreaker`], and a token-bucket
//! [`RateLimiter`]. None of these depend on the domain, so they compose freely.

#![forbid(unsafe_code)]

mod breaker;
mod clock;
mod limiter;
mod retry;
mod timeout;

pub use breaker::{BreakerState, CircuitBreaker};
pub use clock::{Clock, ManualClock, SystemClock};
pub use limiter::RateLimiter;
pub use retry::{retry_if, RetryPolicy};
pub use timeout::{with_timeout, TimeoutError};
