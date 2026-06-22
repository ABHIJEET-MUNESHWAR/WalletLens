//! The command message accepted by the engine's ingest path (CQRS write side).

use walletlens_types::{InvalidEvent, TokenMint, TransferEvent, WalletAddress};

/// A raw, not-yet-validated transfer command from an inbound adapter.
///
/// Strings are parsed and validated into domain types by [`IngestMessage::into_event`],
/// keeping all validation in one place at the boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestMessage {
    /// Transaction signature (base58).
    pub signature: String,
    /// Slot the transfer landed in.
    pub slot: u64,
    /// Source wallet (base58).
    pub source: String,
    /// Destination wallet (base58).
    pub destination: String,
    /// Token mint (base58).
    pub mint: String,
    /// Raw token amount.
    pub amount: u64,
    /// Observation time.
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

impl IngestMessage {
    /// Validate and convert into a domain [`TransferEvent`].
    ///
    /// # Errors
    /// Returns [`InvalidEvent`] when any id is malformed or the transfer is
    /// self-directed / zero-amount.
    pub fn into_event(self) -> Result<TransferEvent, InvalidEvent> {
        let source = WalletAddress::parse("source", &self.source)?;
        let destination = WalletAddress::parse("destination", &self.destination)?;
        let mint = TokenMint::parse(&self.mint)?;
        TransferEvent::new(
            self.signature,
            self.slot,
            source,
            destination,
            mint,
            self.amount,
            self.timestamp,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use walletlens_types::Pubkey;

    fn key(b: u8) -> String {
        Pubkey::new([b; 32]).to_base58()
    }

    #[test]
    fn valid_message_converts() {
        let msg = IngestMessage {
            signature: "sig".into(),
            slot: 1,
            source: key(1),
            destination: key(2),
            mint: key(9),
            amount: 100,
            timestamp: chrono::Utc::now(),
        };
        assert!(msg.into_event().is_ok());
    }

    #[test]
    fn bad_source_is_rejected() {
        let msg = IngestMessage {
            signature: "sig".into(),
            slot: 1,
            source: "!!!".into(),
            destination: key(2),
            mint: key(9),
            amount: 100,
            timestamp: chrono::Utc::now(),
        };
        assert_eq!(msg.into_event().unwrap_err().code(), "bad_id");
    }

    #[test]
    fn self_transfer_is_rejected() {
        let msg = IngestMessage {
            signature: "sig".into(),
            slot: 1,
            source: key(1),
            destination: key(1),
            mint: key(9),
            amount: 100,
            timestamp: chrono::Utc::now(),
        };
        assert_eq!(msg.into_event().unwrap_err().code(), "self_transfer");
    }
}
