//! Transfer events — the raw input signal WalletLens ingests.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::InvalidEvent;
use crate::ids::{TokenMint, WalletAddress};

/// A single token transfer between two wallets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferEvent {
    /// Transaction signature (base58).
    pub signature: String,
    /// Slot the transfer landed in.
    pub slot: u64,
    /// Sending wallet.
    pub source: WalletAddress,
    /// Receiving wallet.
    pub destination: WalletAddress,
    /// Token mint moved.
    pub mint: TokenMint,
    /// Raw token amount (base units).
    pub amount: u64,
    /// When the transfer was observed.
    pub timestamp: DateTime<Utc>,
}

impl TransferEvent {
    /// Construct a validated transfer event.
    ///
    /// # Errors
    /// - [`InvalidEvent::SelfTransfer`] when source == destination.
    /// - [`InvalidEvent::ZeroAmount`] when amount is zero.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        signature: impl Into<String>,
        slot: u64,
        source: WalletAddress,
        destination: WalletAddress,
        mint: TokenMint,
        amount: u64,
        timestamp: DateTime<Utc>,
    ) -> Result<Self, InvalidEvent> {
        let signature = signature.into();
        if source == destination {
            return Err(InvalidEvent::SelfTransfer {
                wallet: source.to_base58(),
            });
        }
        if amount == 0 {
            return Err(InvalidEvent::ZeroAmount { signature });
        }
        Ok(Self {
            signature,
            slot,
            source,
            destination,
            mint,
            amount,
            timestamp,
        })
    }
}

/// The direction of a transfer relative to a wallet under analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// The wallet received tokens.
    Inbound,
    /// The wallet sent tokens.
    Outbound,
}

impl Direction {
    /// A stable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Direction::Inbound => "inbound",
            Direction::Outbound => "outbound",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Pubkey;

    fn wallet(b: u8) -> WalletAddress {
        WalletAddress(Pubkey::new([b; 32]))
    }

    fn mint() -> TokenMint {
        TokenMint(Pubkey::new([9; 32]))
    }

    #[test]
    fn valid_transfer_constructs() {
        let t = TransferEvent::new("sig", 1, wallet(1), wallet(2), mint(), 100, Utc::now());
        assert!(t.is_ok());
    }

    #[test]
    fn self_transfer_rejected() {
        let err = TransferEvent::new("sig", 1, wallet(1), wallet(1), mint(), 100, Utc::now())
            .unwrap_err();
        assert_eq!(err.code(), "self_transfer");
    }

    #[test]
    fn zero_amount_rejected() {
        let err =
            TransferEvent::new("sig", 1, wallet(1), wallet(2), mint(), 0, Utc::now()).unwrap_err();
        assert_eq!(err.code(), "zero_amount");
    }

    #[test]
    fn direction_labels() {
        assert_eq!(Direction::Inbound.label(), "inbound");
        assert_eq!(Direction::Outbound.label(), "outbound");
    }
}
