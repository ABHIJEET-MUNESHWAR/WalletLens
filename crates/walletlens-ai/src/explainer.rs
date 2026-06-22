//! The anomaly explainer port and its deterministic heuristic implementation.
//!
//! An [`AnomalyExplainer`] turns a raw [`AnomalySignal`] into a human-readable
//! [`Explanation`] with a recommended action. The [`HeuristicExplainer`] is a
//! pure, deterministic, template-driven implementation that needs no network —
//! it is the default and the always-available fallback for the LLM explainer.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use walletlens_types::{AnomalyKind, AnomalySignal, Severity};

use crate::error::AiError;

/// A natural-language explanation of an anomaly with a recommended response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Explanation {
    /// A concise summary of what was detected and why it matters.
    pub summary: String,
    /// A concrete recommended action for an analyst.
    pub recommended_action: String,
    /// Confidence in the explanation, `0.0..=1.0`.
    pub confidence: f64,
}

/// Produces [`Explanation`]s for anomaly signals.
#[async_trait]
pub trait AnomalyExplainer: Send + Sync {
    /// Explain a single anomaly signal.
    ///
    /// # Errors
    /// Implementations may return [`AiError`] when an external backend fails;
    /// the heuristic implementation never errors.
    async fn explain(&self, signal: &AnomalySignal) -> Result<Explanation, AiError>;
}

/// A deterministic, template-based explainer (no network).
#[derive(Debug, Clone, Copy, Default)]
pub struct HeuristicExplainer;

impl HeuristicExplainer {
    /// Build the heuristic explanation for a signal (pure, infallible).
    #[must_use]
    pub fn describe(&self, signal: &AnomalySignal) -> Explanation {
        let (summary, action) = match signal.kind {
            AnomalyKind::WashTrading => (
                format!(
                    "Mint {} shows wash-trading: high transfer volume cycling among very few wallets, inflating apparent activity.",
                    signal.subject
                ),
                "Exclude this mint from volume-based rankings and flag the participating wallets for review.".to_string(),
            ),
            AnomalyKind::RugPull => (
                format!(
                    "Mint {} shows rug-pull characteristics: a single wallet controls the overwhelming majority of volume and is dumping.",
                    signal.subject
                ),
                "Alert holders, freeze automated buys for this mint, and snapshot the liquidity position immediately.".to_string(),
            ),
            AnomalyKind::SuddenInflow => (
                format!(
                    "Wallet {} received an abnormally large single inflow, which can precede coordinated activity.",
                    signal.subject
                ),
                "Watch this wallet's next outflows and correlate with related addresses.".to_string(),
            ),
            AnomalyKind::CircularTransfer => (
                format!(
                    "A circular transfer returned tokens to origin {} — a hallmark of self-dealing or obfuscation.",
                    signal.subject
                ),
                "Trace the full cycle and treat intermediary wallets as linked.".to_string(),
            ),
        };

        Explanation {
            summary,
            recommended_action: action,
            confidence: confidence_for(signal.severity),
        }
    }
}

/// Map severity onto a baseline confidence for the heuristic.
fn confidence_for(severity: Severity) -> f64 {
    match severity {
        Severity::Critical => 0.9,
        Severity::High => 0.8,
        Severity::Medium => 0.65,
        Severity::Low => 0.5,
        Severity::Info => 0.4,
    }
}

#[async_trait]
impl AnomalyExplainer for HeuristicExplainer {
    async fn explain(&self, signal: &AnomalySignal) -> Result<Explanation, AiError> {
        Ok(self.describe(signal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn signal(kind: AnomalyKind, severity: Severity) -> AnomalySignal {
        AnomalySignal {
            kind,
            severity,
            subject: "Subj111".to_string(),
            detail: "detail".to_string(),
            detected_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn explains_wash_trading() {
        let e = HeuristicExplainer
            .explain(&signal(AnomalyKind::WashTrading, Severity::High))
            .await
            .unwrap();
        assert!(e.summary.contains("wash-trading"));
        assert!((e.confidence - 0.8).abs() < f64::EPSILON);
    }

    #[tokio::test]
    async fn explains_rug_pull_with_high_confidence() {
        let e = HeuristicExplainer
            .explain(&signal(AnomalyKind::RugPull, Severity::Critical))
            .await
            .unwrap();
        assert!(e.recommended_action.contains("Alert"));
        assert!(e.confidence >= 0.9);
    }

    #[test]
    fn confidence_scales_with_severity() {
        assert!(confidence_for(Severity::Critical) > confidence_for(Severity::Info));
    }

    #[test]
    fn covers_all_kinds() {
        for kind in [
            AnomalyKind::WashTrading,
            AnomalyKind::RugPull,
            AnomalyKind::SuddenInflow,
            AnomalyKind::CircularTransfer,
        ] {
            let e = HeuristicExplainer.describe(&signal(kind, Severity::Medium));
            assert!(!e.summary.is_empty());
            assert!(!e.recommended_action.is_empty());
        }
    }
}
