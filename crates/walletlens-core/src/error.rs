//! Core error types.

use thiserror::Error;

use walletlens_types::InvalidEvent;

/// A failure originating from an outbound port (store, sink).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PortError {
    /// The dependency is temporarily unavailable.
    #[error("dependency unavailable: {0}")]
    Unavailable(String),

    /// The dependency did not respond in time.
    #[error("operation timed out: {0}")]
    Timeout(String),

    /// An unexpected internal failure.
    #[error("internal error: {0}")]
    Internal(String),
}

impl PortError {
    /// Whether retrying could plausibly succeed.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(self, Self::Unavailable(_) | Self::Timeout(_))
    }

    /// A stable, machine-readable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "unavailable",
            Self::Timeout(_) => "timeout",
            Self::Internal(_) => "internal",
        }
    }
}

/// The unified error returned by the [`IntelligenceEngine`](crate::IntelligenceEngine).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CoreError {
    /// An inbound event failed validation.
    #[error(transparent)]
    Invalid(#[from] InvalidEvent),

    /// An outbound port failed.
    #[error(transparent)]
    Port(#[from] PortError),

    /// Ingest was rejected by the rate limiter (back-pressure).
    #[error("ingest throttled by rate limiter")]
    Throttled,
}

impl CoreError {
    /// A stable, machine-readable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Invalid(e) => e.code(),
            Self::Port(e) => e.code(),
            Self::Throttled => "throttled",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_retryability_and_codes() {
        assert!(PortError::Unavailable("x".into()).is_retryable());
        assert!(!PortError::Internal("x".into()).is_retryable());
        assert_eq!(PortError::Timeout("t".into()).code(), "timeout");
    }

    #[test]
    fn core_codes() {
        assert_eq!(CoreError::Throttled.code(), "throttled");
        assert_eq!(
            CoreError::Port(PortError::Unavailable("db".into())).code(),
            "unavailable"
        );
        let e: CoreError = InvalidEvent::ZeroAmount {
            signature: "sig".into(),
        }
        .into();
        assert_eq!(e.code(), "zero_amount");
    }
}
