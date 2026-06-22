//! Error type for the AI explainer layer.

use thiserror::Error;

/// Failures raised while producing an [`crate::Explanation`].
#[derive(Debug, Error)]
pub enum AiError {
    /// The LLM provider returned a transport or protocol error.
    #[error("ai provider error: {0}")]
    Provider(String),

    /// The provider did not respond within the configured budget.
    #[error("ai request timed out")]
    Timeout,

    /// The explainer was invoked but its backend is disabled/unconfigured.
    #[error("ai explainer disabled")]
    Disabled,

    /// The provider response could not be parsed into an explanation.
    #[error("ai response decode error: {0}")]
    Decode(String),
}

impl AiError {
    /// A stable, machine-readable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Provider(_) => "provider",
            Self::Timeout => "timeout",
            Self::Disabled => "disabled",
            Self::Decode(_) => "decode",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable() {
        assert_eq!(AiError::Timeout.code(), "timeout");
        assert_eq!(AiError::Disabled.code(), "disabled");
        assert_eq!(AiError::Provider("x".into()).code(), "provider");
        assert_eq!(AiError::Decode("x".into()).code(), "decode");
    }
}
