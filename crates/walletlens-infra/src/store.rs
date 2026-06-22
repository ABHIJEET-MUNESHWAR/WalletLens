//! An in-memory implementation of [`TransferStore`] backed by `parking_lot`.
//!
//! It maintains secondary indexes (by wallet, by mint) plus insertion order so
//! that read-side queries return in O(k) of the rows produced rather than
//! scanning the whole corpus each time. Distinct mints and wallets are tracked
//! for the aggregate [`IntelligenceStats`].

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use parking_lot::RwLock;

use walletlens_core::{PortError, TransferStore};
use walletlens_types::{IntelligenceStats, Pubkey, TokenMint, TransferEvent, WalletAddress};

#[derive(Default)]
struct Inner {
    transfers: Vec<TransferEvent>,
    seen: HashSet<String>,
    by_wallet: HashMap<Pubkey, Vec<usize>>,
    by_mint: HashMap<Pubkey, Vec<usize>>,
    wallets: HashSet<Pubkey>,
    mints: HashSet<Pubkey>,
}

/// A thread-safe in-memory transfer store. Cheap to share behind an `Arc`.
#[derive(Default)]
pub struct MemoryTransferStore {
    inner: RwLock<Inner>,
}

impl MemoryTransferStore {
    /// Create an empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of stored transfers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inner.read().transfers.len()
    }

    /// Whether the store is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.read().transfers.is_empty()
    }

    fn dedup_key(t: &TransferEvent) -> String {
        format!(
            "{}:{}:{}",
            t.signature,
            t.source.to_base58(),
            t.destination.to_base58()
        )
    }
}

#[async_trait]
impl TransferStore for MemoryTransferStore {
    async fn save_transfers(&self, transfers: Vec<TransferEvent>) -> Result<(), PortError> {
        let mut inner = self.inner.write();
        for t in transfers {
            let key = Self::dedup_key(&t);
            if !inner.seen.insert(key) {
                continue; // idempotent: already stored
            }
            let idx = inner.transfers.len();
            let src = *t.source.0.as_bytes();
            let dst = *t.destination.0.as_bytes();
            let mint = *t.mint.0.as_bytes();
            inner
                .by_wallet
                .entry(Pubkey::new(src))
                .or_default()
                .push(idx);
            inner
                .by_wallet
                .entry(Pubkey::new(dst))
                .or_default()
                .push(idx);
            inner
                .by_mint
                .entry(Pubkey::new(mint))
                .or_default()
                .push(idx);
            inner.wallets.insert(Pubkey::new(src));
            inner.wallets.insert(Pubkey::new(dst));
            inner.mints.insert(Pubkey::new(mint));
            inner.transfers.push(t);
        }
        Ok(())
    }

    async fn by_wallet(&self, wallet: &WalletAddress) -> Result<Vec<TransferEvent>, PortError> {
        let inner = self.inner.read();
        let key = Pubkey::new(*wallet.0.as_bytes());
        Ok(inner
            .by_wallet
            .get(&key)
            .map(|idxs| idxs.iter().map(|&i| inner.transfers[i].clone()).collect())
            .unwrap_or_default())
    }

    async fn by_mint(&self, mint: &TokenMint) -> Result<Vec<TransferEvent>, PortError> {
        let inner = self.inner.read();
        let key = Pubkey::new(*mint.0.as_bytes());
        Ok(inner
            .by_mint
            .get(&key)
            .map(|idxs| idxs.iter().map(|&i| inner.transfers[i].clone()).collect())
            .unwrap_or_default())
    }

    async fn recent(&self, limit: usize) -> Result<Vec<TransferEvent>, PortError> {
        let inner = self.inner.read();
        Ok(inner.transfers.iter().rev().take(limit).cloned().collect())
    }

    async fn all(&self) -> Result<Vec<TransferEvent>, PortError> {
        Ok(self.inner.read().transfers.clone())
    }

    async fn stats(&self) -> Result<IntelligenceStats, PortError> {
        let inner = self.inner.read();
        Ok(IntelligenceStats {
            transfers: inner.transfers.len() as u64,
            wallets: inner.wallets.len() as u64,
            mints: inner.mints.len() as u64,
            ..IntelligenceStats::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn wallet(b: u8) -> WalletAddress {
        WalletAddress(Pubkey::new([b; 32]))
    }

    fn mint(b: u8) -> TokenMint {
        TokenMint(Pubkey::new([b; 32]))
    }

    fn transfer(sig: &str, src: u8, dst: u8, m: u8) -> TransferEvent {
        TransferEvent::new(sig, 1, wallet(src), wallet(dst), mint(m), 100, Utc::now()).unwrap()
    }

    #[tokio::test]
    async fn save_and_query_by_wallet() {
        let store = MemoryTransferStore::new();
        store
            .save_transfers(vec![transfer("a", 1, 2, 9), transfer("b", 2, 3, 9)])
            .await
            .unwrap();
        assert_eq!(store.by_wallet(&wallet(2)).await.unwrap().len(), 2);
        assert_eq!(store.by_wallet(&wallet(1)).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn query_by_mint() {
        let store = MemoryTransferStore::new();
        store
            .save_transfers(vec![transfer("a", 1, 2, 9), transfer("b", 1, 2, 8)])
            .await
            .unwrap();
        assert_eq!(store.by_mint(&mint(9)).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn dedup_is_idempotent() {
        let store = MemoryTransferStore::new();
        store
            .save_transfers(vec![transfer("a", 1, 2, 9)])
            .await
            .unwrap();
        store
            .save_transfers(vec![transfer("a", 1, 2, 9)])
            .await
            .unwrap();
        assert_eq!(store.len(), 1);
    }

    #[tokio::test]
    async fn recent_is_newest_first() {
        let store = MemoryTransferStore::new();
        store
            .save_transfers(vec![transfer("a", 1, 2, 9), transfer("b", 3, 4, 9)])
            .await
            .unwrap();
        let recent = store.recent(1).await.unwrap();
        assert_eq!(recent[0].signature, "b");
    }

    #[tokio::test]
    async fn stats_count_distinct() {
        let store = MemoryTransferStore::new();
        store
            .save_transfers(vec![transfer("a", 1, 2, 9), transfer("b", 3, 4, 8)])
            .await
            .unwrap();
        let stats = store.stats().await.unwrap();
        assert_eq!(stats.transfers, 2);
        assert_eq!(stats.wallets, 4);
        assert_eq!(stats.mints, 2);
    }

    #[tokio::test]
    async fn empty_store_reports_empty() {
        let store = MemoryTransferStore::new();
        assert!(store.is_empty());
        assert!(store.all().await.unwrap().is_empty());
    }
}
