//! Outbound ports the engine depends on (hexagonal architecture).
//!
//! The seams adapters plug into: a [`TransferStore`] (the queryable read
//! model over ingested transfers), an [`EventSink`] (fan-out), and an
//! [`IntelligenceEventStream`] (subscription source). Keeping them as traits
//! keeps the domain free of any database or transport dependency and lets
//! tests use mocks.

use async_trait::async_trait;
use futures::stream::BoxStream;

use walletlens_types::{IntelligenceStats, TokenMint, TransferEvent, WalletAddress};

use crate::error::PortError;
use crate::event::IntelligenceEvent;

/// The persistent, queryable read model over ingested transfers.
///
/// Implementations must be safe to share across tasks (`Send + Sync`).
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait TransferStore: Send + Sync {
    /// Persist a batch of transfers (idempotent on signature+index).
    async fn save_transfers(&self, transfers: Vec<TransferEvent>) -> Result<(), PortError>;

    /// All transfers involving a wallet (as source or destination).
    async fn by_wallet(&self, wallet: &WalletAddress) -> Result<Vec<TransferEvent>, PortError>;

    /// All transfers of a given mint.
    async fn by_mint(&self, mint: &TokenMint) -> Result<Vec<TransferEvent>, PortError>;

    /// The most recent transfers, newest first.
    async fn recent(&self, limit: usize) -> Result<Vec<TransferEvent>, PortError>;

    /// Every transfer in the store (used by batch scans).
    async fn all(&self) -> Result<Vec<TransferEvent>, PortError>;

    /// Aggregate counters.
    async fn stats(&self) -> Result<IntelligenceStats, PortError>;
}

/// A fan-out sink for domain events.
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait EventSink: Send + Sync {
    /// Publish one event to all subscribers (best-effort, non-blocking).
    async fn publish(&self, event: IntelligenceEvent);
}

/// A subscription source for domain events.
pub trait IntelligenceEventStream: Send + Sync {
    /// Open a new live stream of events.
    fn subscribe(&self) -> BoxStream<'static, IntelligenceEvent>;
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compile-time proof the ports are object-safe.
    #[allow(dead_code)]
    fn assert_object_safe(
        _store: &dyn TransferStore,
        _sink: &dyn EventSink,
        _stream: &dyn IntelligenceEventStream,
    ) {
    }

    #[tokio::test]
    async fn mock_store_is_usable() {
        let mut store = MockTransferStore::new();
        store
            .expect_stats()
            .returning(|| Ok(IntelligenceStats::default()));
        assert_eq!(store.stats().await.unwrap(), IntelligenceStats::default());
    }

    #[tokio::test]
    async fn mock_sink_is_usable() {
        let mut sink = MockEventSink::new();
        sink.expect_publish().returning(|_| ());
        sink.publish(IntelligenceEvent::WalletScored {
            score: walletlens_types::WalletScore::empty(WalletAddress(
                walletlens_types::Pubkey::new([2; 32]),
            )),
        })
        .await;
    }
}
