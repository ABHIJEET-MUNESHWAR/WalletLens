//! GraphQL integration tests: wire up a real schema over in-memory adapters and
//! exercise queries, the ingest mutation, and error handling end-to-end.

use std::sync::Arc;

use async_graphql::{Request, Value, Variables};

use walletlens_ai::{AnomalyExplainer, HeuristicExplainer};
use walletlens_api::{build_schema, ApiContext};
use walletlens_core::{
    EventSink, IntelligenceConfig, IntelligenceEngine, IntelligenceEventStream, TransferStore,
};
use walletlens_infra::{BroadcastEventSink, MemoryTransferStore};
use walletlens_types::Pubkey;

fn schema() -> walletlens_api::WalletLensSchema {
    let store: Arc<dyn TransferStore> = Arc::new(MemoryTransferStore::new());
    let sink = Arc::new(BroadcastEventSink::new(1024));
    let events_sink: Arc<dyn EventSink> = sink.clone();
    let stream: Arc<dyn IntelligenceEventStream> = sink.clone();
    let engine = Arc::new(IntelligenceEngine::new(
        store,
        events_sink,
        IntelligenceConfig {
            ingest_capacity: 100_000,
            ingest_refill_per_sec: 0.0,
            ..IntelligenceConfig::default()
        },
    ));
    let explainer: Arc<dyn AnomalyExplainer> = Arc::new(HeuristicExplainer);
    build_schema(ApiContext::new(engine, explainer, stream))
}

fn key(b: u8) -> String {
    Pubkey::new([b; 32]).to_base58()
}

#[tokio::test]
async fn ingest_then_query_stats_and_score() {
    let schema = schema();

    let mutation = r#"
        mutation Ingest($t: [TransferInput!]!) {
            ingestTransfers(transfers: $t) { kind subject }
        }
    "#;
    let vars = Variables::from_json(serde_json::json!({
        "t": [{
            "signature": "sig1",
            "slot": 1,
            "source": key(1),
            "destination": key(2),
            "mint": key(9),
            "amount": 500000
        }]
    }));
    let resp = schema.execute(Request::new(mutation).variables(vars)).await;
    assert!(resp.errors.is_empty(), "errors: {:?}", resp.errors);

    // Stats reflect the ingested transfer.
    let resp = schema
        .execute("{ intelligenceStats { transfers wallets mints } }")
        .await;
    assert!(resp.errors.is_empty());
    if let Value::Object(map) = resp.data {
        let stats = map.get("intelligenceStats").unwrap();
        if let Value::Object(s) = stats {
            assert_eq!(s.get("transfers"), Some(&Value::from(1u64)));
            assert_eq!(s.get("wallets"), Some(&Value::from(2u64)));
        } else {
            panic!("stats not an object");
        }
    } else {
        panic!("data not an object");
    }

    // The wallet can be scored.
    let q = format!(
        "{{ walletScore(address: \"{}\") {{ transfers classification }} }}",
        key(1)
    );
    let resp = schema.execute(q.as_str()).await;
    assert!(resp.errors.is_empty(), "errors: {:?}", resp.errors);
}

#[tokio::test]
async fn bad_address_query_returns_error() {
    let schema = schema();
    let resp = schema
        .execute("{ walletScore(address: \"not-base58!!!\") { transfers } }")
        .await;
    assert!(!resp.errors.is_empty());
}

#[tokio::test]
async fn schema_exposes_api_version() {
    let schema = schema();
    let resp = schema.execute("{ apiVersion }").await;
    assert!(resp.errors.is_empty());
}

#[tokio::test]
async fn explain_anomaly_uses_heuristic() {
    let schema = schema();

    // Ingest a rug-pull pattern so an anomaly exists.
    let mutation = r#"
        mutation Ingest($t: [TransferInput!]!) {
            ingestTransfers(transfers: $t) { kind }
        }
    "#;
    let vars = Variables::from_json(serde_json::json!({
        "t": [
            { "signature": "a", "slot": 1, "source": key(7), "destination": key(5), "mint": key(20), "amount": 500000 },
            { "signature": "b", "slot": 1, "source": key(5), "destination": key(6), "mint": key(20), "amount": 6000000000u64 }
        ]
    }));
    let resp = schema.execute(Request::new(mutation).variables(vars)).await;
    assert!(resp.errors.is_empty(), "errors: {:?}", resp.errors);

    let q = format!(
        "{{ explainAnomaly(subject: \"{}\") {{ summary confidence }} }}",
        key(20)
    );
    let resp = schema.execute(q.as_str()).await;
    assert!(resp.errors.is_empty(), "errors: {:?}", resp.errors);
    // An explanation should be present (rug pull on this mint).
    if let Value::Object(map) = resp.data {
        assert!(map.get("explainAnomaly").is_some());
    }
}
