//! Validation errors for the WalletLens domain.

use thiserror::Error;

/// Why a domain value failed construction.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum InvalidEvent {
    /// A base58 identifier was malformed.
    #[error("invalid {field}: {reason}")]
    BadId {
        /// The field that failed (e.g. `source`, `mint`).
        field: &'static str,
        /// Human-readable reason.
        reason: String,
    },

    /// A transfer's source and destination are identical.
    #[error("self-transfer is not allowed for wallet {wallet}")]
    SelfTransfer {
        /// The offending wallet (base58).
        wallet: String,
    },

    /// A transfer moved zero tokens.
    #[error("transfer amount must be greater than zero (signature {signature})")]
    ZeroAmount {
        /// The offending transaction signature (base58).
        signature: String,
    },
}

impl InvalidEvent {
    /// A stable, machine-readable code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            InvalidEvent::BadId { .. } => "bad_id",
            InvalidEvent::SelfTransfer { .. } => "self_transfer",
            InvalidEvent::ZeroAmount { .. } => "zero_amount",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable() {
        assert_eq!(
            InvalidEvent::BadId {
                field: "mint",
                reason: "x".into()
            }
            .code(),
            "bad_id"
        );
        assert_eq!(
            InvalidEvent::SelfTransfer { wallet: "w".into() }.code(),
            "self_transfer"
        );
        assert_eq!(
            InvalidEvent::ZeroAmount {
                signature: "s".into()
            }
            .code(),
            "zero_amount"
        );
    }

    #[test]
    fn display_is_informative() {
        let e = InvalidEvent::ZeroAmount {
            signature: "abc".into(),
        };
        assert!(e.to_string().contains("abc"));
    }
}
