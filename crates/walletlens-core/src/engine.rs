//! The [`IntelligenceEngine`]: the application service that orchestrates
//! ingest, analysis, and event fan-out.
//!
//! Generic over a [`Clock`] so the rate limiter is deterministic under test.
//! The engine owns no I/O itself — it delegates to the [`TransferStore`] and
//! [`EventSink`] ports — which keeps the domain hexagonal and unit-testable
//! with mocks.

use std::sync::Arc;

use metrics::counter;

use walletlens_resilience::{Clock, RateLimiter, SystemClock};
use walletlens_types::{
    AnomalySignal, IntelligenceStats, TokenHealth, TokenMint, WalletAddress, WalletScore,
};

use crate::config::IntelligenceConfig;
use crate::error::CoreError;
use crate::event::IntelligenceEvent;
use crate::message::IngestMessage;
use crate::ports::{EventSink, TransferStore};
use crate::scoring;

/// Orchestrates the WalletLens analytics pipeline.
pub struct IntelligenceEngine<C: Clock = SystemClock> {
    store: Arc<dyn TransferStore>,
    events: Arc<dyn EventSink>,
    limiter: RateLimiter<C>,
    config: IntelligenceConfig,
}

impl IntelligenceEngine<SystemClock> {
    /// Build an engine using the real system clock.
    #[must_use]
    pub fn new(
        store: Arc<dyn TransferStore>,
        events: Arc<dyn EventSink>,
        config: IntelligenceConfig,
    ) -> Self {
        Self::with_clock(store, events, config, SystemClock)
    }
}

impl<C: Clock> IntelligenceEngine<C> {
    /// Build an engine with an explicit clock (for deterministic tests).
    #[must_use]
    pub fn with_clock(
        store: Arc<dyn TransferStore>,
        events: Arc<dyn EventSink>,
        config: IntelligenceConfig,
        clock: C,
    ) -> Self {
        let limiter = RateLimiter::new(config.ingest_capacity, config.ingest_refill_per_sec, clock);
        Self {
            store,
            events,
            limiter,
            config,
        }
    }

    /// Ingest a batch of raw transfer commands.
    ///
    /// Validates each message, applies rate-limiting back-pressure, persists
    /// the batch, then recomputes intelligence and publishes events. Returns
    /// the events that were published.
    ///
    /// # Errors
    /// - [`CoreError::Throttled`] when the rate limiter rejects the batch.
    /// - [`CoreError::Invalid`] when any message fails validation.
    /// - [`CoreError::Port`] when persistence fails.
    pub async fn ingest(
        &self,
        messages: Vec<IngestMessage>,
    ) -> Result<Vec<IntelligenceEvent>, CoreError> {
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        // Back-pressure: one token per message.
        if !self.limiter.try_acquire_n(messages.len() as f64) {
            counter!("walletlens_ingest_throttled_total").increment(1);
            return Err(CoreError::Throttled);
        }

        let mut transfers = Vec::with_capacity(messages.len());
        for msg in messages {
            transfers.push(msg.into_event()?);
        }
        self.store.save_transfers(transfers.clone()).await?;
        counter!("walletlens_transfers_ingested_total").increment(transfers.len() as u64);

        // Recompute intelligence over the full corpus (CQRS read-model refresh).
        let all = self.store.all().await?;
        let mut emitted = Vec::new();

        let scores = scoring::score_all_wallets(&all, self.config.parallel_threshold);
        for score in scores {
            let event = IntelligenceEvent::WalletScored { score };
            self.events.publish(event.clone()).await;
            emitted.push(event);
        }
        counter!("walletlens_wallets_scored_total")
            .increment(emitted.len().try_into().unwrap_or(u64::MAX));

        let assessments = scoring::assess_all_tokens(&all, self.config.parallel_threshold);
        for health in assessments {
            let event = IntelligenceEvent::TokenAssessed { health };
            self.events.publish(event.clone()).await;
            emitted.push(event);
        }

        for signal in scoring::detect_anomalies(&all) {
            counter!("walletlens_anomalies_detected_total").increment(1);
            let event = IntelligenceEvent::AnomalyDetected { signal };
            self.events.publish(event.clone()).await;
            emitted.push(event);
        }

        Ok(emitted)
    }

    /// Score a single wallet from its stored transfers (read side).
    ///
    /// # Errors
    /// Returns [`CoreError::Port`] when the store query fails.
    pub async fn wallet_score(&self, wallet: &WalletAddress) -> Result<WalletScore, CoreError> {
        let transfers = self.store.by_wallet(wallet).await?;
        Ok(scoring::score_wallet(wallet, &transfers))
    }

    /// Assess a single token from its stored transfers (read side).
    ///
    /// # Errors
    /// Returns [`CoreError::Port`] when the store query fails.
    pub async fn token_health(&self, mint: &TokenMint) -> Result<TokenHealth, CoreError> {
        let transfers = self.store.by_mint(mint).await?;
        Ok(scoring::assess_token(mint, &transfers))
    }

    /// The top smart-money wallets by score (read side).
    ///
    /// # Errors
    /// Returns [`CoreError::Port`] when the store query fails.
    pub async fn top_smart_money(&self, limit: usize) -> Result<Vec<WalletScore>, CoreError> {
        let all = self.store.all().await?;
        let mut scores = scoring::score_all_wallets(&all, self.config.parallel_threshold);
        scores.sort_by(|a, b| {
            b.smart_money_score
                .partial_cmp(&a.smart_money_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scores.truncate(limit);
        Ok(scores)
    }

    /// All currently detected anomalies (read side).
    ///
    /// # Errors
    /// Returns [`CoreError::Port`] when the store query fails.
    pub async fn anomalies(&self) -> Result<Vec<AnomalySignal>, CoreError> {
        let all = self.store.all().await?;
        Ok(scoring::detect_anomalies(&all))
    }

    /// Aggregate statistics (read side).
    ///
    /// # Errors
    /// Returns [`CoreError::Port`] when the store query fails.
    pub async fn stats(&self) -> Result<IntelligenceStats, CoreError> {
        Ok(self.store.stats().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{MockEventSink, MockTransferStore};
    use chrono::Utc;
    use walletlens_resilience::ManualClock;
    use walletlens_types::Pubkey;

    fn key(b: u8) -> String {
        Pubkey::new([b; 32]).to_base58()
    }

    fn msg(src: u8, dst: u8, amount: u64) -> IngestMessage {
        IngestMessage {
            signature: format!("sig{src}{dst}{amount}"),
            slot: 1,
            source: key(src),
            destination: key(dst),
            mint: key(9),
            amount,
            timestamp: Utc::now(),
        }
    }

    fn engine_with(
        store: MockTransferStore,
        sink: MockEventSink,
    ) -> IntelligenceEngine<ManualClock> {
        IntelligenceEngine::with_clock(
            Arc::new(store),
            Arc::new(sink),
            IntelligenceConfig::default(),
            ManualClock::new(Utc::now()),
        )
    }

    #[tokio::test]
    async fn empty_ingest_is_noop() {
        let engine = engine_with(MockTransferStore::new(), MockEventSink::new());
        assert!(engine.ingest(vec![]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn ingest_persists_and_emits() {
        let mut store = MockTransferStore::new();
        store.expect_save_transfers().returning(|_| Ok(()));
        store.expect_all().returning(|| {
            Ok(vec![walletlens_types::TransferEvent::new(
                "sig",
                1,
                WalletAddress(Pubkey::new([1; 32])),
                WalletAddress(Pubkey::new([2; 32])),
                TokenMint(Pubkey::new([9; 32])),
                100,
                Utc::now(),
            )
            .unwrap()])
        });
        let mut sink = MockEventSink::new();
        sink.expect_publish().returning(|_| ());

        let engine = engine_with(store, sink);
        let emitted = engine.ingest(vec![msg(1, 2, 100)]).await.unwrap();
        assert!(!emitted.is_empty());
    }

    #[tokio::test]
    async fn throttles_past_capacity() {
        let store = MockTransferStore::new();
        let sink = MockEventSink::new();
        let engine = IntelligenceEngine::with_clock(
            Arc::new(store),
            Arc::new(sink),
            IntelligenceConfig {
                ingest_capacity: 1,
                ingest_refill_per_sec: 0.0,
                ..IntelligenceConfig::default()
            },
            ManualClock::new(Utc::now()),
        );
        // Two messages but capacity is 1 => throttled.
        let err = engine
            .ingest(vec![msg(1, 2, 1), msg(3, 4, 1)])
            .await
            .unwrap_err();
        assert_eq!(err.code(), "throttled");
    }

    #[tokio::test]
    async fn invalid_message_surfaces_error() {
        let mut store = MockTransferStore::new();
        store.expect_save_transfers().returning(|_| Ok(()));
        let sink = MockEventSink::new();
        let engine = engine_with(store, sink);
        let mut bad = msg(1, 2, 100);
        bad.source = "!!!".into();
        assert_eq!(engine.ingest(vec![bad]).await.unwrap_err().code(), "bad_id");
    }

    #[tokio::test]
    async fn wallet_score_reads_store() {
        let mut store = MockTransferStore::new();
        store.expect_by_wallet().returning(|_| Ok(vec![]));
        let engine = engine_with(store, MockEventSink::new());
        let s = engine
            .wallet_score(&WalletAddress(Pubkey::new([1; 32])))
            .await
            .unwrap();
        assert_eq!(s.transfers, 0);
    }

    #[tokio::test]
    async fn stats_proxies_store() {
        let mut store = MockTransferStore::new();
        store
            .expect_stats()
            .returning(|| Ok(IntelligenceStats::default()));
        let engine = engine_with(store, MockEventSink::new());
        assert_eq!(engine.stats().await.unwrap(), IntelligenceStats::default());
    }

    #[tokio::test]
    async fn top_smart_money_is_sorted() {
        let mut store = MockTransferStore::new();
        store.expect_all().returning(|| {
            let mut ts = Vec::new();
            for cp in 10..40u8 {
                ts.push(
                    walletlens_types::TransferEvent::new(
                        format!("s{cp}"),
                        1,
                        WalletAddress(Pubkey::new([1; 32])),
                        WalletAddress(Pubkey::new([cp; 32])),
                        TokenMint(Pubkey::new([9; 32])),
                        500_000,
                        Utc::now(),
                    )
                    .unwrap(),
                );
            }
            Ok(ts)
        });
        let engine = engine_with(store, MockEventSink::new());
        let top = engine.top_smart_money(3).await.unwrap();
        assert!(top.len() <= 3);
        // Sorted descending.
        for w in top.windows(2) {
            assert!(w[0].smart_money_score >= w[1].smart_money_score);
        }
    }
}
