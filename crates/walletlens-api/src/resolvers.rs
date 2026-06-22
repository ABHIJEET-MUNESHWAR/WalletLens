//! Query, mutation, and subscription resolvers.
//!
//! All resolvers are thin: they translate wire types to/from the domain and
//! delegate to the [`IntelligenceEngine`]. Anti-corruption views keep the
//! schema stable across internal refactors.

use async_graphql::{Context, Object, Subscription};
use futures::{Stream, StreamExt};

use walletlens_types::{TokenMint, WalletAddress};

use crate::context::{to_err, ApiContext};
use crate::model::{
    AnomalyView, ExplanationView, IntelligenceEventView, IntelligenceStatsView, TokenHealthView,
    TransferInput, WalletScoreView,
};

/// Read-side queries (CQRS).
pub struct QueryRoot;

#[Object]
impl QueryRoot {
    /// The API version string.
    async fn api_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    /// Score a single wallet by its base58 address.
    async fn wallet_score(
        &self,
        ctx: &Context<'_>,
        address: String,
    ) -> async_graphql::Result<WalletScoreView> {
        let api = ctx.data::<ApiContext>()?;
        let wallet = WalletAddress::parse("address", &address).map_err(to_err)?;
        let score = api.engine.wallet_score(&wallet).await.map_err(to_err)?;
        Ok(score.into())
    }

    /// The top smart-money wallets, highest score first.
    async fn top_smart_money(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = 10)] limit: u64,
    ) -> async_graphql::Result<Vec<WalletScoreView>> {
        let api = ctx.data::<ApiContext>()?;
        let scores = api
            .engine
            .top_smart_money(limit as usize)
            .await
            .map_err(to_err)?;
        Ok(scores.into_iter().map(Into::into).collect())
    }

    /// Assess a single token's health by its mint base58.
    async fn token_health(
        &self,
        ctx: &Context<'_>,
        mint: String,
    ) -> async_graphql::Result<TokenHealthView> {
        let api = ctx.data::<ApiContext>()?;
        let mint = TokenMint::parse(&mint).map_err(to_err)?;
        let health = api.engine.token_health(&mint).await.map_err(to_err)?;
        Ok(health.into())
    }

    /// All currently detected anomalies.
    async fn anomalies(&self, ctx: &Context<'_>) -> async_graphql::Result<Vec<AnomalyView>> {
        let api = ctx.data::<ApiContext>()?;
        let signals = api.engine.anomalies().await.map_err(to_err)?;
        Ok(signals.into_iter().map(Into::into).collect())
    }

    /// Aggregate intelligence statistics.
    async fn intelligence_stats(
        &self,
        ctx: &Context<'_>,
    ) -> async_graphql::Result<IntelligenceStatsView> {
        let api = ctx.data::<ApiContext>()?;
        let stats = api.engine.stats().await.map_err(to_err)?;
        Ok(stats.into())
    }

    /// Produce a natural-language explanation of the highest-severity anomaly
    /// for a subject (wallet or mint base58), using the AI explainer. Falls back
    /// to the deterministic heuristic when no LLM is configured.
    async fn explain_anomaly(
        &self,
        ctx: &Context<'_>,
        subject: String,
    ) -> async_graphql::Result<Option<ExplanationView>> {
        let api = ctx.data::<ApiContext>()?;
        let signals = api.engine.anomalies().await.map_err(to_err)?;
        let chosen = signals
            .into_iter()
            .filter(|s| s.subject == subject)
            .max_by_key(|s| s.severity);
        match chosen {
            None => Ok(None),
            Some(signal) => {
                let explanation = api.explainer.explain(&signal).await.map_err(to_err)?;
                Ok(Some(explanation.into()))
            }
        }
    }
}

/// Write-side mutations (CQRS).
pub struct MutationRoot;

#[Object]
impl MutationRoot {
    /// Ingest a batch of transfers; returns the events that were emitted.
    async fn ingest_transfers(
        &self,
        ctx: &Context<'_>,
        transfers: Vec<TransferInput>,
    ) -> async_graphql::Result<Vec<IntelligenceEventView>> {
        let api = ctx.data::<ApiContext>()?;
        let messages = transfers
            .into_iter()
            .map(TransferInput::into_message)
            .collect();
        let emitted = api.engine.ingest(messages).await.map_err(to_err)?;
        Ok(emitted.into_iter().map(Into::into).collect())
    }
}

/// Live subscriptions over the intelligence event feed.
pub struct SubscriptionRoot;

#[Subscription]
impl SubscriptionRoot {
    /// Stream every intelligence event as it is produced.
    async fn intelligence_events(
        &self,
        ctx: &Context<'_>,
    ) -> async_graphql::Result<impl Stream<Item = IntelligenceEventView>> {
        let api = ctx.data::<ApiContext>()?;
        Ok(api.events.subscribe().map(IntelligenceEventView::from))
    }

    /// Stream only anomaly-detection events (alerts).
    async fn anomaly_alerts(
        &self,
        ctx: &Context<'_>,
    ) -> async_graphql::Result<impl Stream<Item = IntelligenceEventView>> {
        let api = ctx.data::<ApiContext>()?;
        Ok(api
            .events
            .subscribe()
            .filter(|e| {
                let is_anomaly = matches!(
                    e,
                    walletlens_core::IntelligenceEvent::AnomalyDetected { .. }
                );
                async move { is_anomaly }
            })
            .map(IntelligenceEventView::from))
    }
}
