//! # walletlens-types
//!
//! Pure domain types for WalletLens — no I/O, no framework dependencies. These
//! model the inputs (transfer events) and outputs (wallet scores, token health,
//! anomaly signals) of the intelligence engine, with validation pushed into the
//! constructors so illegal states cannot be represented.

#![forbid(unsafe_code)]

pub mod anomaly;
pub mod error;
pub mod ids;
pub mod score;
pub mod token;
pub mod transfer;

pub use anomaly::{AnomalyKind, AnomalySignal, IntelligenceStats, Severity};
pub use error::InvalidEvent;
pub use ids::{Pubkey, TokenMint, WalletAddress};
pub use score::{WalletClass, WalletScore};
pub use token::{TokenFlag, TokenHealth};
pub use transfer::{Direction, TransferEvent};
