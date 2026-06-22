//! The intelligence event model (the write-side notifications WalletLens emits).
//!
//! Every meaningful state change the engine makes is published as an
//! [`IntelligenceEvent`] so downstream consumers (GraphQL subscriptions,
//! streaming sinks, alerting) can react without polling.

use serde::{Deserialize, Serialize};

use walletlens_types::{AnomalySignal, TokenHealth, WalletScore};

/// A domain event emitted by the engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum IntelligenceEvent {
    /// A wallet's score was (re)computed.
    WalletScored {
        /// The freshly computed score.
        score: WalletScore,
    },
    /// A token's health was assessed.
    TokenAssessed {
        /// The freshly computed health report.
        health: TokenHealth,
    },
    /// An anomaly was detected.
    AnomalyDetected {
        /// The anomaly signal.
        signal: AnomalySignal,
    },
}

impl IntelligenceEvent {
    /// A stable, machine-readable kind label.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::WalletScored { .. } => "wallet_scored",
            Self::TokenAssessed { .. } => "token_assessed",
            Self::AnomalyDetected { .. } => "anomaly_detected",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use walletlens_types::{Pubkey, WalletAddress};

    fn wallet() -> WalletAddress {
        WalletAddress(Pubkey::new([1; 32]))
    }

    #[test]
    fn kinds_are_stable() {
        let e = IntelligenceEvent::WalletScored {
            score: WalletScore::empty(wallet()),
        };
        assert_eq!(e.kind(), "wallet_scored");
    }

    #[test]
    fn round_trips_through_json() {
        let e = IntelligenceEvent::WalletScored {
            score: WalletScore::empty(wallet()),
        };
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains("wallet_scored"));
        let back: IntelligenceEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(back, e);
    }
}
