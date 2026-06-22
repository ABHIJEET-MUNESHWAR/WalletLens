//! # walletlens-core
//!
//! The WalletLens domain core (hexagonal architecture). It owns:
//!
//! - the **ports** ([`TransferStore`], [`EventSink`], [`IntelligenceEventStream`])
//!   that adapters plug into;
//! - the **pure analytics** in [`scoring`] — wallet scoring, token health, and
//!   anomaly detection — with `rayon`-parallel batch entry points;
//! - the **event model** ([`IntelligenceEvent`]) published on every state change
//!   (CQRS write-side notifications);
//! - the [`IntelligenceEngine`] application service that wires ingest →
//!   persistence → analysis → fan-out, with rate-limiting back-pressure.
//!
//! The core depends only on `walletlens-types` and `walletlens-resilience`; it
//! has no knowledge of any database or transport.

#![forbid(unsafe_code)]

mod config;
mod engine;
mod error;
mod event;
mod message;
mod ports;
pub mod scoring;

pub use config::IntelligenceConfig;
pub use engine::IntelligenceEngine;
pub use error::{CoreError, PortError};
pub use event::IntelligenceEvent;
pub use message::IngestMessage;
pub use ports::{EventSink, IntelligenceEventStream, TransferStore};

#[cfg(test)]
pub use ports::{MockEventSink, MockTransferStore};

// Re-export the clock abstractions so adapters and the engine share one type.
pub use walletlens_resilience::{Clock, ManualClock, SystemClock};
