//! End-to-end pipeline test: simulator -> engine -> store + sink.
//!
//! Drives the deterministic [`SimTransferSource`] through a real
//! [`IntelligenceEngine`] backed by the in-memory store and broadcast sink,
//! then asserts the embedded anomaly patterns are detected.

use std::sync::Arc;

use walletlens_core::{
    EventSink, IngestMessage, IntelligenceConfig, IntelligenceEngine, IntelligenceEventStream,
    TransferStore,
};
use walletlens_infra::{BroadcastEventSink, MemoryTransferStore, SimPlan, SimTransferSource};
use walletlens_types::AnomalyKind;

#[tokio::test]
async fn simulated_stream_detects_known_anomalies() {
    let store: Arc<dyn TransferStore> = Arc::new(MemoryTransferStore::new());
    let sink = Arc::new(BroadcastEventSink::new(4096));
    let events: Arc<dyn EventSink> = sink.clone();

    let engine = IntelligenceEngine::new(
        store.clone(),
        events,
        IntelligenceConfig {
            ingest_capacity: 100_000,
            ingest_refill_per_sec: 0.0,
            ..IntelligenceConfig::default()
        },
    );

    let messages: Vec<IngestMessage> = SimTransferSource::new(SimPlan::default()).generate();
    let count = messages.len();
    let emitted = engine.ingest(messages).await.expect("ingest");

    // The store captured every simulated transfer.
    assert_eq!(store.all().await.unwrap().len(), count);
    // Events were emitted for scores/assessments/anomalies.
    assert!(!emitted.is_empty());

    // The wash-trading ring and rug pull are surfaced.
    let anomalies = engine.anomalies().await.unwrap();
    assert!(anomalies.iter().any(|a| a.kind == AnomalyKind::WashTrading));
    assert!(anomalies.iter().any(|a| a.kind == AnomalyKind::RugPull));
}

#[tokio::test]
async fn subscription_observes_live_events() {
    let store: Arc<dyn TransferStore> = Arc::new(MemoryTransferStore::new());
    let sink = Arc::new(BroadcastEventSink::new(4096));
    let stream_handle: Arc<dyn IntelligenceEventStream> = sink.clone();
    let events: Arc<dyn EventSink> = sink.clone();

    let mut stream = stream_handle.subscribe();

    let engine = IntelligenceEngine::new(
        store,
        events,
        IntelligenceConfig {
            ingest_capacity: 100_000,
            ingest_refill_per_sec: 0.0,
            ..IntelligenceConfig::default()
        },
    );

    let plan = SimPlan {
        retail_transfers: 4,
        smart_money_transfers: 0,
        wash_cycles: 0,
        include_rug_pull: false,
    };
    engine
        .ingest(SimTransferSource::new(plan).generate())
        .await
        .expect("ingest");

    // At least one event is observable on the live subscription.
    use futures::StreamExt;
    let first = stream.next().await;
    assert!(first.is_some());
}
