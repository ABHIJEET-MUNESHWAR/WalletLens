//! Composition root: build the engine, the schema, the HTTP app, and run the server.

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use async_graphql::http::{playground_source, GraphQLPlaygroundConfig};
use async_graphql_axum::{GraphQLRequest, GraphQLResponse, GraphQLSubscription};
use axum::extract::Extension;
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use axum::{Json, Router};
use metrics_exporter_prometheus::PrometheusHandle;
use serde_json::json;
use tower_http::trace::TraceLayer;

use walletlens_ai::{AnomalyExplainer, HeuristicExplainer};
use walletlens_api::{build_schema, ApiContext, WalletLensSchema};
use walletlens_core::{
    EventSink, IntelligenceConfig, IntelligenceEngine, IntelligenceEventStream, TransferStore,
};
use walletlens_infra::{BroadcastEventSink, MemoryTransferStore};

use crate::config::{Advisor, ServeArgs};
use crate::telemetry;

/// Select the anomaly explainer for `advisor`.
///
/// When the `llm` feature is enabled and `Advisor::Llm` is requested, an
/// [`walletlens_ai::LlmExplainer`] is built from environment configuration (it
/// degrades to the heuristic on any failure). Otherwise the deterministic
/// [`HeuristicExplainer`] is used.
pub fn build_explainer(advisor: Advisor) -> Arc<dyn AnomalyExplainer> {
    match advisor {
        Advisor::Heuristic => Arc::new(HeuristicExplainer),
        Advisor::Llm => build_llm_explainer(),
    }
}

#[cfg(feature = "llm")]
fn build_llm_explainer() -> Arc<dyn AnomalyExplainer> {
    use walletlens_ai::{LlmConfig, LlmExplainer};
    let config = LlmConfig {
        api_key: std::env::var("WALLETLENS_LLM_API_KEY").unwrap_or_default(),
        endpoint: std::env::var("WALLETLENS_LLM_ENDPOINT")
            .unwrap_or_else(|_| LlmConfig::default().endpoint),
        model: std::env::var("WALLETLENS_LLM_MODEL").unwrap_or_else(|_| LlmConfig::default().model),
        ..LlmConfig::default()
    };
    match LlmExplainer::new(config) {
        Ok(explainer) => Arc::new(explainer),
        Err(e) => {
            tracing::warn!(error = %e, "failed to build LLM explainer; using heuristic");
            Arc::new(HeuristicExplainer)
        }
    }
}

#[cfg(not(feature = "llm"))]
fn build_llm_explainer() -> Arc<dyn AnomalyExplainer> {
    tracing::warn!("LLM advisor requested but the `llm` feature is not enabled; using heuristic");
    Arc::new(HeuristicExplainer)
}

/// Wire a fresh engine plus the broadcast sink that backs subscriptions.
///
/// The same [`BroadcastEventSink`] is shared as both the engine's [`EventSink`]
/// (write side) and the API's [`IntelligenceEventStream`] (read side), so every
/// event the engine publishes is fanned out to live subscribers.
#[must_use]
pub fn build_context(event_capacity: usize, advisor: Advisor) -> ApiContext {
    let store: Arc<dyn TransferStore> = Arc::new(MemoryTransferStore::new());
    let sink = Arc::new(BroadcastEventSink::new(event_capacity));
    let events: Arc<dyn IntelligenceEventStream> = sink.clone();
    let event_sink: Arc<dyn EventSink> = sink;
    let engine = Arc::new(IntelligenceEngine::new(
        store,
        event_sink,
        IntelligenceConfig::default(),
    ));
    let explainer = build_explainer(advisor);
    ApiContext::new(engine, explainer, events)
}

/// Assemble the axum application: GraphQL HTTP + WebSocket, health probes, metrics.
pub fn build_app(schema: WalletLensSchema, metrics: PrometheusHandle) -> Router {
    Router::new()
        .route("/graphql", get(playground).post(graphql_handler))
        .route_service("/graphql/ws", GraphQLSubscription::new(schema.clone()))
        .route("/health/live", get(health_live))
        .route("/health/ready", get(health_ready))
        .route("/metrics", get(metrics_handler))
        .layer(Extension(schema))
        .layer(Extension(metrics))
        .layer(TraceLayer::new_for_http())
}

/// Build engine + schema + app and serve until a shutdown signal arrives.
///
/// # Errors
/// Returns an error if metrics setup, address parsing, or binding fails.
pub async fn run_server(args: ServeArgs) -> Result<()> {
    let metrics = telemetry::init_metrics()?;
    let schema = build_schema(build_context(args.event_capacity, args.advisor));
    let app = build_app(schema, metrics);

    let addr: SocketAddr = format!("{}:{}", args.host, args.port)
        .parse()
        .with_context(|| format!("invalid bind address {}:{}", args.host, args.port))?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    tracing::info!(%addr, "walletlens API listening (GraphQL at /graphql, subscriptions at /graphql/ws)");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("server error")?;
    tracing::info!("shutdown complete");
    Ok(())
}

async fn playground() -> impl IntoResponse {
    Html(playground_source(
        GraphQLPlaygroundConfig::new("/graphql").subscription_endpoint("/graphql/ws"),
    ))
}

async fn graphql_handler(
    Extension(schema): Extension<WalletLensSchema>,
    req: GraphQLRequest,
) -> GraphQLResponse {
    metrics::counter!("walletlens_graphql_requests_total").increment(1);
    schema.execute(req.into_inner()).await.into()
}

async fn health_live() -> impl IntoResponse {
    Json(json!({ "status": "live" }))
}

async fn health_ready() -> impl IntoResponse {
    Json(json!({ "status": "ready" }))
}

async fn metrics_handler(Extension(handle): Extension<PrometheusHandle>) -> impl IntoResponse {
    handle.render()
}

/// Resolve when the process receives Ctrl-C or SIGTERM.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("received Ctrl-C, shutting down"),
        _ = terminate => tracing::info!("received SIGTERM, shutting down"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use metrics_exporter_prometheus::PrometheusBuilder;
    use tower::ServiceExt;

    fn test_app() -> Router {
        let metrics = PrometheusBuilder::new().build_recorder().handle();
        let schema = build_schema(build_context(256, Advisor::Heuristic));
        build_app(schema, metrics)
    }

    #[tokio::test]
    async fn health_ready_returns_ok() {
        let app = test_app();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/health/ready")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn metrics_endpoint_renders() {
        let app = test_app();
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn graphql_query_over_http() {
        let app = test_app();
        let body = serde_json::to_vec(&json!({ "query": "{ apiVersion }" })).unwrap();
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/graphql")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn ingest_mutation_over_http() {
        let app = test_app();
        let mutation = json!({
            "query": format!(
                "mutation {{ ingestTransfers(transfers: [{{ signature: \"s\", slot: 1, source: \"{}\", destination: \"{}\", mint: \"{}\", amount: 100 }}]) {{ kind }} }}",
                walletlens_types::Pubkey::new([1; 32]).to_base58(),
                walletlens_types::Pubkey::new([2; 32]).to_base58(),
                walletlens_types::Pubkey::new([9; 32]).to_base58(),
            )
        });
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/graphql")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&mutation).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    #[test]
    fn build_heuristic_explainer_works() {
        let _explainer = build_explainer(Advisor::Heuristic);
    }
}
