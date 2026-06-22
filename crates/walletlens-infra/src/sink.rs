//! A `tokio::sync::broadcast` event sink that also serves subscriptions.
//!
//! [`BroadcastEventSink`] implements both [`EventSink`] (fan-out from the
//! engine) and [`IntelligenceEventStream`] (live subscription for the GraphQL
//! subscription resolver), so a single instance wires the write side to the
//! read side.

use async_trait::async_trait;
use futures::stream::BoxStream;
use futures::StreamExt;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;

use walletlens_core::{EventSink, IntelligenceEvent, IntelligenceEventStream};

/// A multi-producer, multi-consumer event fan-out.
pub struct BroadcastEventSink {
    tx: broadcast::Sender<IntelligenceEvent>,
}

impl BroadcastEventSink {
    /// Create a sink whose per-subscriber buffer holds `capacity` events.
    ///
    /// Slow subscribers that lag beyond `capacity` drop the oldest events
    /// (the channel applies back-pressure by lagging, never by blocking the
    /// engine).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (tx, _) = broadcast::channel(capacity.max(1));
        Self { tx }
    }

    /// The number of live subscribers.
    #[must_use]
    pub fn subscriber_count(&self) -> usize {
        self.tx.receiver_count()
    }
}

impl Default for BroadcastEventSink {
    fn default() -> Self {
        Self::new(1024)
    }
}

#[async_trait]
impl EventSink for BroadcastEventSink {
    async fn publish(&self, event: IntelligenceEvent) {
        // A send error only means there are no subscribers — not a failure.
        let _ = self.tx.send(event);
    }
}

impl IntelligenceEventStream for BroadcastEventSink {
    fn subscribe(&self) -> BoxStream<'static, IntelligenceEvent> {
        BroadcastStream::new(self.tx.subscribe())
            .filter_map(|result| async move { result.ok() })
            .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use walletlens_types::{Pubkey, WalletAddress, WalletScore};

    fn event(b: u8) -> IntelligenceEvent {
        IntelligenceEvent::WalletScored {
            score: WalletScore::empty(WalletAddress(Pubkey::new([b; 32]))),
        }
    }

    #[tokio::test]
    async fn subscriber_receives_published_events() {
        let sink = BroadcastEventSink::new(16);
        let mut stream = sink.subscribe();
        assert_eq!(sink.subscriber_count(), 1);
        sink.publish(event(1)).await;
        sink.publish(event(2)).await;
        assert_eq!(stream.next().await.unwrap().kind(), "wallet_scored");
        assert_eq!(stream.next().await.unwrap().kind(), "wallet_scored");
    }

    #[tokio::test]
    async fn publish_without_subscribers_is_ok() {
        let sink = BroadcastEventSink::default();
        sink.publish(event(1)).await; // must not panic
        assert_eq!(sink.subscriber_count(), 0);
    }
}
