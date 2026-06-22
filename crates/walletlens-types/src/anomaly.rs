//! Anomaly signals and aggregate statistics.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The category of a detected anomaly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnomalyKind {
    /// Circular transfers that inflate apparent volume.
    WashTrading,
    /// A large, rapid outflow consistent with a rug pull.
    RugPull,
    /// A sudden, abnormally large inflow to a wallet.
    SuddenInflow,
    /// A transfer cycle returning tokens to the origin.
    CircularTransfer,
}

impl AnomalyKind {
    /// A stable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            AnomalyKind::WashTrading => "wash_trading",
            AnomalyKind::RugPull => "rug_pull",
            AnomalyKind::SuddenInflow => "sudden_inflow",
            AnomalyKind::CircularTransfer => "circular_transfer",
        }
    }
}

/// Severity ordering for anomalies (and other signals).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Informational.
    Info,
    /// Low concern.
    Low,
    /// Moderate concern.
    Medium,
    /// High concern.
    High,
    /// Critical — likely active abuse.
    Critical,
}

impl Severity {
    /// A stable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
            Severity::Critical => "critical",
        }
    }
}

/// A detected anomaly with its subject and supporting detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnomalySignal {
    /// What kind of anomaly was detected.
    pub kind: AnomalyKind,
    /// How severe it is.
    pub severity: Severity,
    /// The subject (a wallet or mint base58, depending on `kind`).
    pub subject: String,
    /// A human-readable explanation of the evidence.
    pub detail: String,
    /// When it was detected.
    pub detected_at: DateTime<Utc>,
}

/// Aggregate counters for the intelligence read model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntelligenceStats {
    /// Transfers ingested.
    pub transfers: u64,
    /// Distinct wallets observed.
    pub wallets: u64,
    /// Distinct mints observed.
    pub mints: u64,
    /// Wallet scores computed.
    pub scores_computed: u64,
    /// Token assessments computed.
    pub tokens_assessed: u64,
    /// Anomalies detected.
    pub anomalies: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_orders() {
        assert!(Severity::Critical > Severity::High);
        assert!(Severity::High > Severity::Medium);
        assert!(Severity::Low > Severity::Info);
    }

    #[test]
    fn kind_labels() {
        assert_eq!(AnomalyKind::WashTrading.label(), "wash_trading");
        assert_eq!(AnomalyKind::RugPull.label(), "rug_pull");
    }

    #[test]
    fn stats_default_zero() {
        let s = IntelligenceStats::default();
        assert_eq!(s.transfers, 0);
        assert_eq!(s.anomalies, 0);
    }
}
