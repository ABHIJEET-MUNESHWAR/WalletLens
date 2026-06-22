//! A deterministic transfer simulator (no RNG).
//!
//! [`SimTransferSource`] emits a reproducible stream of [`IngestMessage`]s that
//! embeds well-known on-chain patterns so the analytics and anomaly detectors
//! have something meaningful to find:
//!
//! - **retail** wallets making small, diverse transfers;
//! - one **smart-money** wallet trading large volume across many counterparties;
//! - a **wash-trading ring** cycling tokens A -> B -> C -> A on one mint;
//! - a **rug pull**: a single wallet draining the overwhelming majority of a
//!   mint's volume in a rapid dump.
//!
//! Because generation is a pure function of the configured counts, the same
//! configuration always yields the same transfers — ideal for tests and demos.

use chrono::{Duration, TimeZone, Utc};

use walletlens_core::IngestMessage;
use walletlens_types::Pubkey;

/// How many of each pattern to generate.
#[derive(Debug, Clone, Copy)]
pub struct SimPlan {
    /// Number of retail transfers to emit.
    pub retail_transfers: u32,
    /// Number of large smart-money transfers to emit.
    pub smart_money_transfers: u32,
    /// Number of full wash-trading cycles (each is 3 transfers).
    pub wash_cycles: u32,
    /// Whether to include a rug-pull dump.
    pub include_rug_pull: bool,
}

impl Default for SimPlan {
    fn default() -> Self {
        Self {
            retail_transfers: 60,
            smart_money_transfers: 30,
            wash_cycles: 8,
            include_rug_pull: true,
        }
    }
}

/// Deterministic generator of inbound transfer commands.
#[derive(Debug, Clone, Copy, Default)]
pub struct SimTransferSource {
    plan: SimPlan,
}

impl SimTransferSource {
    /// Build a source from a plan.
    #[must_use]
    pub fn new(plan: SimPlan) -> Self {
        Self { plan }
    }

    /// Generate the full deterministic batch of transfer messages.
    #[must_use]
    pub fn generate(&self) -> Vec<IngestMessage> {
        let mut out = Vec::new();
        let mut seq: u64 = 0;
        let base = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).single().unwrap();

        // Reserved roles (fixed byte tags keep them stable across runs):
        //   1        = smart-money wallet
        //   2,3,4    = wash-trading ring (A,B,C)
        //   5        = rug-pull controller
        //   6        = rug-pull liquidity sink
        //   10..     = retail / counterparties
        let retail_mint = key(200);
        let wash_mint = key(201);
        let rug_mint = key(202);

        // Retail: small transfers from many distinct senders to many receivers.
        for i in 0..self.plan.retail_transfers {
            let src = 10 + (i % 40) as u8;
            let dst = 50 + (i % 37) as u8;
            if src == dst {
                continue;
            }
            out.push(msg(
                &mut seq,
                base,
                src,
                dst,
                &retail_mint,
                1_000 + u64::from(i) * 7,
            ));
        }

        // Smart money: wallet 1 sends large amounts to many counterparties.
        for i in 0..self.plan.smart_money_transfers {
            let dst = 90 + (i % 30) as u8;
            out.push(msg(
                &mut seq,
                base,
                1,
                dst,
                &retail_mint,
                750_000 + u64::from(i) * 1_000,
            ));
        }

        // Wash trading: tight A->B->C->A cycle on its own mint.
        for _ in 0..self.plan.wash_cycles {
            out.push(msg(&mut seq, base, 2, 3, &wash_mint, 1_000_000));
            out.push(msg(&mut seq, base, 3, 4, &wash_mint, 1_000_000));
            out.push(msg(&mut seq, base, 4, 2, &wash_mint, 1_000_000));
        }

        // Rug pull: controller (5) dumps a dominant share to the sink (6).
        if self.plan.include_rug_pull {
            out.push(msg(&mut seq, base, 7, 5, &rug_mint, 500_000));
            out.push(msg(&mut seq, base, 8, 5, &rug_mint, 500_000));
            out.push(msg(&mut seq, base, 5, 6, &rug_mint, 50_000_000));
            out.push(msg(&mut seq, base, 5, 6, &rug_mint, 6_000_000_000));
        }

        out
    }
}

fn key(b: u8) -> String {
    Pubkey::new([b; 32]).to_base58()
}

fn msg(
    seq: &mut u64,
    base: chrono::DateTime<Utc>,
    src: u8,
    dst: u8,
    mint: &str,
    amount: u64,
) -> IngestMessage {
    let n = *seq;
    *seq += 1;
    IngestMessage {
        signature: format!("SIM{n:08}"),
        slot: 1_000 + n,
        source: key(src),
        destination: key(dst),
        mint: mint.to_string(),
        amount,
        timestamp: base + Duration::seconds(n as i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic() {
        let a = SimTransferSource::default().generate();
        let b = SimTransferSource::default().generate();
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }

    #[test]
    fn all_messages_validate() {
        for m in SimTransferSource::default().generate() {
            assert!(m.into_event().is_ok());
        }
    }

    #[test]
    fn includes_wash_and_rug_patterns() {
        let plan = SimPlan {
            retail_transfers: 0,
            smart_money_transfers: 0,
            wash_cycles: 2,
            include_rug_pull: true,
        };
        let msgs = SimTransferSource::new(plan).generate();
        // 2 cycles * 3 + 4 rug-pull transfers = 10.
        assert_eq!(msgs.len(), 10);
    }

    #[test]
    fn empty_plan_yields_nothing() {
        let plan = SimPlan {
            retail_transfers: 0,
            smart_money_transfers: 0,
            wash_cycles: 0,
            include_rug_pull: false,
        };
        assert!(SimTransferSource::new(plan).generate().is_empty());
    }
}
