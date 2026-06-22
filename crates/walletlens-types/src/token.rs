//! Token health assessment outputs.

use serde::{Deserialize, Serialize};

use crate::ids::TokenMint;

/// A risk flag raised against a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenFlag {
    /// Holdings are concentrated in very few wallets.
    HighConcentration,
    /// Buy/sell volume looks artificially inflated (wash trading).
    WashTradingSuspected,
    /// Very few transfers / counterparties.
    LowLiquidity,
    /// A large fraction of supply moved out rapidly.
    RapidDump,
}

impl TokenFlag {
    /// A stable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            TokenFlag::HighConcentration => "high_concentration",
            TokenFlag::WashTradingSuspected => "wash_trading_suspected",
            TokenFlag::LowLiquidity => "low_liquidity",
            TokenFlag::RapidDump => "rapid_dump",
        }
    }
}

/// A computed health assessment for a token mint. `health_score` is `0.0..=1.0`
/// where higher is healthier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenHealth {
    /// The mint assessed.
    pub mint: TokenMint,
    /// Distinct wallets that held/moved the token.
    pub holders: u64,
    /// Total transfer volume (base units).
    pub total_volume: u128,
    /// Number of transfers observed.
    pub transfers: u64,
    /// Share of volume attributable to the single busiest wallet (`0.0..=1.0`).
    pub top_holder_share: f64,
    /// Composite health score (`0.0..=1.0`).
    pub health_score: f64,
    /// Raised risk flags.
    pub flags: Vec<TokenFlag>,
}

impl TokenHealth {
    /// An empty assessment for a token with no observed activity.
    #[must_use]
    pub fn empty(mint: TokenMint) -> Self {
        Self {
            mint,
            holders: 0,
            total_volume: 0,
            transfers: 0,
            top_holder_share: 0.0,
            health_score: 0.0,
            flags: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Pubkey;

    #[test]
    fn flag_labels() {
        assert_eq!(TokenFlag::HighConcentration.label(), "high_concentration");
        assert_eq!(
            TokenFlag::WashTradingSuspected.label(),
            "wash_trading_suspected"
        );
    }

    #[test]
    fn empty_health_has_no_flags() {
        let h = TokenHealth::empty(TokenMint(Pubkey::new([2; 32])));
        assert!(h.flags.is_empty());
        assert_eq!(h.holders, 0);
    }
}
