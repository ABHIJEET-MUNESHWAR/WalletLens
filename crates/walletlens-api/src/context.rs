//! Schema assembly and the shared request context.

use std::sync::Arc;

use async_graphql::{Error, Schema};

use walletlens_ai::AnomalyExplainer;
use walletlens_core::{IntelligenceEngine, IntelligenceEventStream};

use crate::resolvers::{MutationRoot, QueryRoot, SubscriptionRoot};

/// Per-process context injected into every resolver.
#[derive(Clone)]
pub struct ApiContext {
    /// The engine backing all reads, mutations, and stats.
    pub engine: Arc<IntelligenceEngine>,
    /// The generative-AI anomaly explainer (heuristic or LLM).
    pub explainer: Arc<dyn AnomalyExplainer>,
    /// The subscription source for the live event feed.
    pub events: Arc<dyn IntelligenceEventStream>,
}

impl ApiContext {
    /// Create a context around shared collaborators.
    #[must_use]
    pub fn new(
        engine: Arc<IntelligenceEngine>,
        explainer: Arc<dyn AnomalyExplainer>,
        events: Arc<dyn IntelligenceEventStream>,
    ) -> Self {
        Self {
            engine,
            explainer,
            events,
        }
    }
}

/// The concrete schema type (queries + mutations + subscription).
pub type WalletLensSchema = Schema<QueryRoot, MutationRoot, SubscriptionRoot>;

/// Build the executable schema, injecting `ctx` and bounding query cost with
/// depth and complexity limits.
#[must_use]
pub fn build_schema(ctx: ApiContext) -> WalletLensSchema {
    Schema::build(QueryRoot, MutationRoot, SubscriptionRoot)
        .data(ctx)
        .limit_depth(12)
        .limit_complexity(512)
        .finish()
}

/// Convert any displayable error into an `async-graphql` error.
///
/// `async_graphql::Error` has no blanket `From<E: Display>`, so resolvers funnel
/// fallible calls through this helper.
pub(crate) fn to_err<E: std::fmt::Display>(e: E) -> Error {
    Error::new(e.to_string())
}
