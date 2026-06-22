//! # walletlens-api
//!
//! The GraphQL surface for WalletLens. It exposes the intelligence read model
//! as queries (wallet scores, token health, anomalies, stats, and an AI-backed
//! anomaly explanation), ingest as a mutation, and live event/anomaly feeds as
//! subscriptions. The wire schema is decoupled from the domain by anti-corruption
//! view/input types in [`model`], so internal refactors never break the API
//! contract.

#![forbid(unsafe_code)]

mod context;
mod model;
mod resolvers;

pub use context::{build_schema, ApiContext, WalletLensSchema};
pub use model::{
    AnomalyView, ExplanationView, IntelligenceEventView, IntelligenceStatsView, TokenHealthView,
    TransferInput, WalletScoreView,
};
pub use resolvers::{MutationRoot, QueryRoot, SubscriptionRoot};
