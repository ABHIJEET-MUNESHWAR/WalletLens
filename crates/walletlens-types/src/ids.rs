//! Validated identifier newtypes: wallet addresses, token mints, signatures.

use serde::{Deserialize, Serialize};

use crate::error::InvalidEvent;

/// A 32-byte Solana public key, stored raw and rendered as base58.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pubkey([u8; 32]);

impl Pubkey {
    /// Wrap raw bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Parse a base58 key into 32 bytes.
    ///
    /// # Errors
    /// Returns a message if the string is not valid base58 or not 32 bytes.
    pub fn from_base58(s: &str) -> Result<Self, String> {
        let bytes = bs58::decode(s)
            .into_vec()
            .map_err(|e| format!("invalid base58: {e}"))?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| "expected 32 bytes".to_string())?;
        Ok(Self(arr))
    }

    /// The raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Render as base58.
    #[must_use]
    pub fn to_base58(&self) -> String {
        bs58::encode(self.0).into_string()
    }
}

impl std::fmt::Display for Pubkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_base58())
    }
}

impl Serialize for Pubkey {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_base58())
    }
}

impl<'de> Deserialize<'de> for Pubkey {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Pubkey::from_base58(&s).map_err(serde::de::Error::custom)
    }
}

/// A wallet address (newtype over [`Pubkey`] for type-safety at call sites).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WalletAddress(pub Pubkey);

impl WalletAddress {
    /// Parse from base58, tagging the field for error reporting.
    ///
    /// # Errors
    /// Returns [`InvalidEvent::BadId`] when the key is malformed.
    pub fn parse(field: &'static str, s: &str) -> Result<Self, InvalidEvent> {
        Pubkey::from_base58(s)
            .map(WalletAddress)
            .map_err(|reason| InvalidEvent::BadId { field, reason })
    }

    /// Render as base58.
    #[must_use]
    pub fn to_base58(&self) -> String {
        self.0.to_base58()
    }
}

impl std::fmt::Display for WalletAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A token mint address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TokenMint(pub Pubkey);

impl TokenMint {
    /// Parse from base58, tagging the field for error reporting.
    ///
    /// # Errors
    /// Returns [`InvalidEvent::BadId`] when the key is malformed.
    pub fn parse(s: &str) -> Result<Self, InvalidEvent> {
        Pubkey::from_base58(s)
            .map(TokenMint)
            .map_err(|reason| InvalidEvent::BadId {
                field: "mint",
                reason,
            })
    }

    /// Render as base58.
    #[must_use]
    pub fn to_base58(&self) -> String {
        self.0.to_base58()
    }
}

impl std::fmt::Display for TokenMint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pubkey_base58_round_trip() {
        let k = Pubkey::new([7u8; 32]);
        let s = k.to_base58();
        assert_eq!(Pubkey::from_base58(&s).unwrap(), k);
    }

    #[test]
    fn pubkey_rejects_wrong_length() {
        assert!(Pubkey::from_base58("abc").is_err());
    }

    #[test]
    fn wallet_parse_tags_field() {
        let err = WalletAddress::parse("source", "!!!").unwrap_err();
        assert_eq!(err.code(), "bad_id");
    }

    #[test]
    fn mint_parse_round_trip() {
        let m = TokenMint(Pubkey::new([3u8; 32]));
        let parsed = TokenMint::parse(&m.to_base58()).unwrap();
        assert_eq!(parsed, m);
    }

    #[test]
    fn serde_is_base58_string() {
        let w = WalletAddress(Pubkey::new([1u8; 32]));
        let json = serde_json::to_string(&w).unwrap();
        assert!(json.starts_with('"'));
        let back: WalletAddress = serde_json::from_str(&json).unwrap();
        assert_eq!(back, w);
    }
}
