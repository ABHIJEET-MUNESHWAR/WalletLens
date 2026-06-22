//! Wallet scoring outputs.

use serde::{Deserialize, Serialize};

use crate::ids::WalletAddress;

/// A behavioral classification for a wallet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletClass {
    /// Not enough signal to classify.
    Unknown,
    /// Ordinary low-volume participant.
    Retail,
    /// Consistently profitable / early mover.
    SmartMoney,
    /// Very large balance / volume mover.
    Whale,
    /// High-frequency automated pattern.
    Bot,
    /// Linked to suspicious activity.
    Suspicious,
}

impl WalletClass {
    /// A stable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            WalletClass::Unknown => "unknown",
            WalletClass::Retail => "retail",
            WalletClass::SmartMoney => "smart_money",
            WalletClass::Whale => "whale",
            WalletClass::Bot => "bot",
            WalletClass::Suspicious => "suspicious",
        }
    }
}

/// A computed behavioral score for a wallet. Scores are in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WalletScore {
    /// The wallet scored.
    pub wallet: WalletAddress,
    /// How active the wallet is (transfer count / recency).
    pub activity_score: f64,
    /// Likelihood the wallet is "smart money".
    pub smart_money_score: f64,
    /// Risk that the wallet is involved in malicious activity.
    pub risk_score: f64,
    /// Total transfers observed for this wallet.
    pub transfers: u64,
    /// Distinct counterparties.
    pub counterparties: u64,
    /// The derived classification.
    pub classification: WalletClass,
}

impl WalletScore {
    /// An empty score for a wallet with no observed activity.
    #[must_use]
    pub fn empty(wallet: WalletAddress) -> Self {
        Self {
            wallet,
            activity_score: 0.0,
            smart_money_score: 0.0,
            risk_score: 0.0,
            transfers: 0,
            counterparties: 0,
            classification: WalletClass::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Pubkey;

    #[test]
    fn class_labels() {
        assert_eq!(WalletClass::SmartMoney.label(), "smart_money");
        assert_eq!(WalletClass::Suspicious.label(), "suspicious");
    }

    #[test]
    fn empty_score_is_unknown() {
        let s = WalletScore::empty(WalletAddress(Pubkey::new([1; 32])));
        assert_eq!(s.classification, WalletClass::Unknown);
        assert_eq!(s.transfers, 0);
    }
}
