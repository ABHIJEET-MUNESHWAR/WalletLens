//! # walletlens-infra
//!
//! Concrete adapters that plug into the `walletlens-core` ports:
//!
//! - [`MemoryTransferStore`] — an in-memory [`TransferStore`](walletlens_core::TransferStore)
//!   with by-wallet / by-mint secondary indexes;
//! - [`BroadcastEventSink`] — a `tokio::broadcast` sink that is simultaneously
//!   an [`EventSink`](walletlens_core::EventSink) and an
//!   [`IntelligenceEventStream`](walletlens_core::IntelligenceEventStream);
//! - [`SimTransferSource`] — a deterministic transfer generator embedding known
//!   anomaly patterns (wash trading, rug pull, smart money) for tests/demos;
//! - [`PgTransferStore`] (feature `postgres`) — a slot-range partitioned
//!   Postgres store using runtime `sqlx`.

#![forbid(unsafe_code)]

mod sink;
mod source;
mod store;

#[cfg(feature = "postgres")]
mod pg;

pub use sink::BroadcastEventSink;
pub use source::{SimPlan, SimTransferSource};
pub use store::MemoryTransferStore;

#[cfg(feature = "postgres")]
pub use pg::PgTransferStore;
