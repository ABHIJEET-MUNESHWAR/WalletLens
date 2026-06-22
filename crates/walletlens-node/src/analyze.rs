//! The `analyze` command: run the deterministic simulator through the engine
//! and print an intelligence report (stats, top smart money, anomalies, and an
//! AI explanation of the most severe anomaly).

use std::sync::Arc;

use anyhow::Result;

use walletlens_core::{
    EventSink, IntelligenceConfig, IntelligenceEngine, IntelligenceEventStream, TransferStore,
};
use walletlens_infra::{BroadcastEventSink, MemoryTransferStore, SimPlan, SimTransferSource};
use walletlens_types::{AnomalySignal, IntelligenceStats, WalletScore};

use crate::config::AnalyzeArgs;
use crate::startup::build_explainer;

/// The structured outcome of an analysis run.
#[derive(Debug, Clone)]
pub struct AnalysisReport {
    /// Number of transfers fed through the engine.
    pub transfers_ingested: usize,
    /// Aggregate statistics after ingest.
    pub stats: IntelligenceStats,
    /// Top smart-money wallets (highest score first).
    pub top_smart_money: Vec<WalletScore>,
    /// All detected anomalies.
    pub anomalies: Vec<AnomalySignal>,
    /// AI explanation of the most severe anomaly, if any.
    pub headline_explanation: Option<String>,
}

/// Run an analysis over the simulated feed and return a structured report.
///
/// # Errors
/// Returns an error if ingest or any read-side query fails.
pub async fn analyze(args: &AnalyzeArgs) -> Result<AnalysisReport> {
    let store: Arc<dyn TransferStore> = Arc::new(MemoryTransferStore::new());
    let sink = Arc::new(BroadcastEventSink::new(4096));
    let _stream: Arc<dyn IntelligenceEventStream> = sink.clone();
    let events: Arc<dyn EventSink> = sink;

    let engine = IntelligenceEngine::new(
        store,
        events,
        IntelligenceConfig {
            // Disable throttling for a one-shot batch analysis.
            ingest_capacity: u32::MAX,
            ingest_refill_per_sec: 0.0,
            ..IntelligenceConfig::default()
        },
    );

    let plan = SimPlan {
        retail_transfers: args.retail,
        smart_money_transfers: args.smart_money,
        wash_cycles: args.wash_cycles,
        include_rug_pull: args.rug_pull,
    };
    let messages = SimTransferSource::new(plan).generate();
    let transfers_ingested = messages.len();
    engine.ingest(messages).await?;

    let stats = engine.stats().await?;
    let top_smart_money = engine.top_smart_money(5).await?;
    let anomalies = engine.anomalies().await?;

    let explainer = build_explainer(args.advisor);
    let headline_explanation = match anomalies.iter().max_by_key(|a| a.severity) {
        Some(top) => explainer
            .explain(top)
            .await
            .ok()
            .map(|e| format!("{} — {}", e.summary, e.recommended_action)),
        None => None,
    };

    Ok(AnalysisReport {
        transfers_ingested,
        stats,
        top_smart_money,
        anomalies,
        headline_explanation,
    })
}

/// Run the analysis and print a human-readable report to stdout.
///
/// # Errors
/// Propagates any failure from [`analyze`].
pub async fn run_analyze(args: &AnalyzeArgs) -> Result<()> {
    let report = analyze(args).await?;

    println!("WalletLens analysis report");
    println!("==========================");
    println!("transfers ingested : {}", report.transfers_ingested);
    println!(
        "distinct wallets   : {}  mints: {}",
        report.stats.wallets, report.stats.mints
    );
    println!();
    println!("Top smart money:");
    for (i, s) in report.top_smart_money.iter().enumerate() {
        println!(
            "  {}. {}  smart={:.3} risk={:.3} class={} ({} transfers, {} counterparties)",
            i + 1,
            s.wallet.to_base58(),
            s.smart_money_score,
            s.risk_score,
            s.classification.label(),
            s.transfers,
            s.counterparties,
        );
    }
    println!();
    println!("Anomalies ({} total):", report.anomalies.len());
    for a in &report.anomalies {
        println!(
            "  [{}] {} on {} — {}",
            a.severity.label(),
            a.kind.label(),
            a.subject,
            a.detail,
        );
    }
    if let Some(explanation) = &report.headline_explanation {
        println!();
        println!("AI explanation of the top anomaly:");
        println!("  {explanation}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn analysis_detects_patterns() {
        let report = analyze(&AnalyzeArgs::default()).await.unwrap();
        assert!(report.transfers_ingested > 0);
        assert!(!report.anomalies.is_empty());
        assert!(report.headline_explanation.is_some());
    }

    #[tokio::test]
    async fn analysis_without_patterns_has_no_anomalies() {
        let args = AnalyzeArgs {
            retail: 4,
            smart_money: 0,
            wash_cycles: 0,
            rug_pull: false,
            ..AnalyzeArgs::default()
        };
        let report = analyze(&args).await.unwrap();
        assert!(report.anomalies.is_empty());
        assert!(report.headline_explanation.is_none());
    }
}
