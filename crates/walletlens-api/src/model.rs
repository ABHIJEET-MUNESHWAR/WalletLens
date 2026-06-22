//! GraphQL anti-corruption types: output views and inputs with conversions to
//! and from the domain. Keeps the wire schema decoupled from core types.

use async_graphql::{InputObject, SimpleObject};

use walletlens_ai::Explanation;
use walletlens_core::IntelligenceEvent;
use walletlens_types::{
    AnomalySignal, IntelligenceStats, TokenFlag, TokenHealth, WalletClass, WalletScore,
};

/// A wallet score as seen on the wire.
#[derive(Debug, Clone, SimpleObject)]
pub struct WalletScoreView {
    /// Wallet address (base58).
    pub wallet: String,
    /// Activity score (`0..1`).
    pub activity_score: f64,
    /// Smart-money likelihood (`0..1`).
    pub smart_money_score: f64,
    /// Risk score (`0..1`).
    pub risk_score: f64,
    /// Transfers observed.
    pub transfers: u64,
    /// Distinct counterparties.
    pub counterparties: u64,
    /// Behavioral classification label.
    pub classification: String,
}

impl From<WalletScore> for WalletScoreView {
    fn from(s: WalletScore) -> Self {
        Self {
            wallet: s.wallet.to_base58(),
            activity_score: s.activity_score,
            smart_money_score: s.smart_money_score,
            risk_score: s.risk_score,
            transfers: s.transfers,
            counterparties: s.counterparties,
            classification: class_label(s.classification).to_string(),
        }
    }
}

const fn class_label(c: WalletClass) -> &'static str {
    c.label()
}

/// A token health assessment as seen on the wire.
#[derive(Debug, Clone, SimpleObject)]
pub struct TokenHealthView {
    /// Mint address (base58).
    pub mint: String,
    /// Distinct holders.
    pub holders: u64,
    /// Total volume (base units, as string to avoid u128 overflow on the wire).
    pub total_volume: String,
    /// Transfers observed.
    pub transfers: u64,
    /// Busiest sender's share of outflow (`0..1`).
    pub top_holder_share: f64,
    /// Composite health score (`0..1`).
    pub health_score: f64,
    /// Raised risk-flag labels.
    pub flags: Vec<String>,
}

impl From<TokenHealth> for TokenHealthView {
    fn from(h: TokenHealth) -> Self {
        Self {
            mint: h.mint.to_base58(),
            holders: h.holders,
            total_volume: h.total_volume.to_string(),
            transfers: h.transfers,
            top_holder_share: h.top_holder_share,
            health_score: h.health_score,
            flags: h.flags.iter().map(|f| flag_label(*f).to_string()).collect(),
        }
    }
}

const fn flag_label(f: TokenFlag) -> &'static str {
    f.label()
}

/// An anomaly signal as seen on the wire.
#[derive(Debug, Clone, SimpleObject)]
pub struct AnomalyView {
    /// Anomaly kind label.
    pub kind: String,
    /// Severity label.
    pub severity: String,
    /// Subject (wallet or mint base58).
    pub subject: String,
    /// Human-readable evidence.
    pub detail: String,
}

impl From<AnomalySignal> for AnomalyView {
    fn from(a: AnomalySignal) -> Self {
        Self {
            kind: a.kind.label().to_string(),
            severity: a.severity.label().to_string(),
            subject: a.subject,
            detail: a.detail,
        }
    }
}

/// Aggregate intelligence counters as seen on the wire.
#[derive(Debug, Clone, SimpleObject)]
pub struct IntelligenceStatsView {
    /// Transfers ingested.
    pub transfers: u64,
    /// Distinct wallets observed.
    pub wallets: u64,
    /// Distinct mints observed.
    pub mints: u64,
}

impl From<IntelligenceStats> for IntelligenceStatsView {
    fn from(s: IntelligenceStats) -> Self {
        Self {
            transfers: s.transfers,
            wallets: s.wallets,
            mints: s.mints,
        }
    }
}

/// An AI explanation as seen on the wire.
#[derive(Debug, Clone, SimpleObject)]
pub struct ExplanationView {
    /// Concise summary.
    pub summary: String,
    /// Recommended action.
    pub recommended_action: String,
    /// Confidence (`0..1`).
    pub confidence: f64,
}

impl From<Explanation> for ExplanationView {
    fn from(e: Explanation) -> Self {
        Self {
            summary: e.summary,
            recommended_action: e.recommended_action,
            confidence: e.confidence,
        }
    }
}

/// A flattened intelligence event for subscriptions.
#[derive(Debug, Clone, SimpleObject)]
pub struct IntelligenceEventView {
    /// Event kind label.
    pub kind: String,
    /// The subject wallet/mint involved, if applicable (base58).
    pub subject: Option<String>,
}

impl From<IntelligenceEvent> for IntelligenceEventView {
    fn from(e: IntelligenceEvent) -> Self {
        let (kind, subject) = match &e {
            IntelligenceEvent::WalletScored { score } => {
                ("wallet_scored", Some(score.wallet.to_base58()))
            }
            IntelligenceEvent::TokenAssessed { health } => {
                ("token_assessed", Some(health.mint.to_base58()))
            }
            IntelligenceEvent::AnomalyDetected { signal } => {
                ("anomaly_detected", Some(signal.subject.clone()))
            }
        };
        Self {
            kind: kind.to_string(),
            subject,
        }
    }
}

/// A raw transfer to ingest.
#[derive(Debug, Clone, InputObject)]
pub struct TransferInput {
    /// Transaction signature (base58).
    pub signature: String,
    /// Slot the transfer landed in.
    pub slot: u64,
    /// Source wallet (base58).
    pub source: String,
    /// Destination wallet (base58).
    pub destination: String,
    /// Token mint (base58).
    pub mint: String,
    /// Raw token amount.
    pub amount: u64,
}

impl TransferInput {
    /// Convert into a core ingest message (validation happens in the engine).
    pub(crate) fn into_message(self) -> walletlens_core::IngestMessage {
        walletlens_core::IngestMessage {
            signature: self.signature,
            slot: self.slot,
            source: self.source,
            destination: self.destination,
            mint: self.mint,
            amount: self.amount,
            timestamp: chrono::Utc::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use walletlens_types::{Pubkey, WalletAddress};

    #[test]
    fn wallet_score_view_maps() {
        let v: WalletScoreView = WalletScore::empty(WalletAddress(Pubkey::new([1; 32]))).into();
        assert_eq!(v.classification, "unknown");
        assert_eq!(v.transfers, 0);
    }

    #[test]
    fn transfer_input_converts() {
        let input = TransferInput {
            signature: "sig".into(),
            slot: 1,
            source: Pubkey::new([1; 32]).to_base58(),
            destination: Pubkey::new([2; 32]).to_base58(),
            mint: Pubkey::new([9; 32]).to_base58(),
            amount: 100,
        };
        let msg = input.into_message();
        assert_eq!(msg.amount, 100);
        assert!(msg.into_event().is_ok());
    }
}
