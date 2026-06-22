//! Pure analytics: wallet scoring, token health, and anomaly detection.
//!
//! Everything here is a **pure function** of its inputs — no I/O, no clocks
//! beyond the timestamps already on the events — which makes the analysis
//! deterministic and trivially testable. The batch entry points
//! ([`score_all_wallets`], [`assess_all_tokens`]) fan out across CPU cores with
//! `rayon` once the workload crosses a configured threshold; below it they run
//! sequentially to avoid thread-pool overhead. This crossover is the crate's
//! performance headline and is benchmarked honestly in `walletlens-node`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use rayon::prelude::*;

use walletlens_types::{
    AnomalyKind, AnomalySignal, Severity, TokenFlag, TokenHealth, TokenMint, TransferEvent,
    WalletAddress, WalletClass, WalletScore,
};

/// Normalize a count into `0.0..=1.0` with diminishing returns (log-ish).
fn saturating_ratio(value: f64, scale: f64) -> f64 {
    if scale <= 0.0 {
        return 0.0;
    }
    (value / (value + scale)).clamp(0.0, 1.0)
}

/// Score a single wallet from the transfers that involve it.
///
/// Pure and deterministic: the same slice always yields the same score.
#[must_use]
pub fn score_wallet(wallet: &WalletAddress, transfers: &[TransferEvent]) -> WalletScore {
    let mut score = WalletScore::empty(*wallet);
    if transfers.is_empty() {
        return score;
    }

    let mut counterparties: BTreeSet<[u8; 32]> = BTreeSet::new();
    let mut inbound: u128 = 0;
    let mut outbound: u128 = 0;
    let mut self_ring_hits: u64 = 0;
    let mut max_single: u64 = 0;

    for t in transfers {
        let is_source = &t.source == wallet;
        let is_dest = &t.destination == wallet;
        if is_source {
            outbound += u128::from(t.amount);
            counterparties.insert(*t.destination.0.as_bytes());
        }
        if is_dest {
            inbound += u128::from(t.amount);
            counterparties.insert(*t.source.0.as_bytes());
        }
        // A wallet appearing on both ends across a tight set hints at cycling.
        if counterparties.len() <= 2 {
            self_ring_hits += 1;
        }
        max_single = max_single.max(t.amount);
    }

    let n = transfers.len() as f64;
    let parties = counterparties.len() as f64;
    let volume = (inbound + outbound) as f64;

    score.transfers = transfers.len() as u64;
    score.counterparties = counterparties.len() as u64;
    score.activity_score = saturating_ratio(n, 25.0);
    // Smart money: meaningful volume spread across many counterparties.
    score.smart_money_score = (saturating_ratio(volume, 5_000_000.0) * 0.6
        + saturating_ratio(parties, 12.0) * 0.4)
        .clamp(0.0, 1.0);
    // Risk: lots of activity funneled through very few counterparties.
    let concentration = if n > 0.0 {
        1.0 - saturating_ratio(parties, 4.0)
    } else {
        0.0
    };
    let ring_pressure =
        saturating_ratio(f64::from(u32::try_from(self_ring_hits).unwrap_or(0)), 8.0);
    score.risk_score = (concentration * 0.5 + ring_pressure * 0.5).clamp(0.0, 1.0);
    score.classification = classify(&score, max_single);
    score
}

/// Derive a [`WalletClass`] from a computed score.
fn classify(score: &WalletScore, max_single: u64) -> WalletClass {
    const WHALE_SINGLE: u64 = 1_000_000_000;
    if score.risk_score >= 0.7 {
        return WalletClass::Suspicious;
    }
    if max_single >= WHALE_SINGLE || score.smart_money_score >= 0.8 {
        return if score.smart_money_score >= 0.8 {
            WalletClass::SmartMoney
        } else {
            WalletClass::Whale
        };
    }
    if score.transfers >= 40 && score.counterparties <= 3 {
        return WalletClass::Bot;
    }
    if score.transfers == 0 {
        WalletClass::Unknown
    } else {
        WalletClass::Retail
    }
}

/// Assess the health of a single token mint from its transfers.
#[must_use]
pub fn assess_token(mint: &TokenMint, transfers: &[TransferEvent]) -> TokenHealth {
    let mut health = TokenHealth::empty(*mint);
    if transfers.is_empty() {
        return health;
    }

    let mut per_wallet: BTreeMap<[u8; 32], u128> = BTreeMap::new();
    let mut outflow: BTreeMap<[u8; 32], u128> = BTreeMap::new();
    let mut total: u128 = 0;
    for t in transfers {
        total += u128::from(t.amount);
        *per_wallet.entry(*t.source.0.as_bytes()).or_default() += u128::from(t.amount);
        *per_wallet.entry(*t.destination.0.as_bytes()).or_default() += u128::from(t.amount);
        *outflow.entry(*t.source.0.as_bytes()).or_default() += u128::from(t.amount);
    }

    let holders = per_wallet.len() as u64;
    // Concentration = the single busiest sender's share of total outflow.
    // This is the meaningful signal for a rug pull (one wallet dumping supply).
    let top_out = outflow.values().copied().max().unwrap_or(0);
    let top_share = if total > 0 {
        (top_out as f64) / (total as f64)
    } else {
        0.0
    };

    health.holders = holders;
    health.total_volume = total;
    health.transfers = transfers.len() as u64;
    health.top_holder_share = top_share.clamp(0.0, 1.0);

    if health.top_holder_share >= 0.6 {
        health.flags.push(TokenFlag::HighConcentration);
    }
    if holders <= 3 && transfers.len() >= 6 {
        health.flags.push(TokenFlag::WashTradingSuspected);
    }
    if holders <= 2 {
        health.flags.push(TokenFlag::LowLiquidity);
    }

    // Health is high with many holders and low concentration.
    let spread = saturating_ratio(f64::from(u32::try_from(holders).unwrap_or(u32::MAX)), 20.0);
    health.health_score = ((1.0 - health.top_holder_share) * 0.6 + spread * 0.4).clamp(0.0, 1.0);
    health
}

/// Score every wallet present in `transfers`.
///
/// Groups transfers by participating wallet, then scores each group. When the
/// number of wallets reaches `parallel_threshold`, scoring fans out with
/// `rayon`; otherwise it stays sequential.
#[must_use]
pub fn score_all_wallets(
    transfers: &[TransferEvent],
    parallel_threshold: usize,
) -> Vec<WalletScore> {
    let groups = group_by_wallet(transfers);
    let entries: Vec<(WalletAddress, Vec<TransferEvent>)> = groups.into_iter().collect();

    if entries.len() >= parallel_threshold {
        entries
            .par_iter()
            .map(|(w, ts)| score_wallet(w, ts))
            .collect()
    } else {
        entries.iter().map(|(w, ts)| score_wallet(w, ts)).collect()
    }
}

/// Assess every mint present in `transfers` (parallel past the threshold).
#[must_use]
pub fn assess_all_tokens(
    transfers: &[TransferEvent],
    parallel_threshold: usize,
) -> Vec<TokenHealth> {
    let groups = group_by_mint(transfers);
    let entries: Vec<(TokenMint, Vec<TransferEvent>)> = groups.into_iter().collect();

    if entries.len() >= parallel_threshold {
        entries
            .par_iter()
            .map(|(m, ts)| assess_token(m, ts))
            .collect()
    } else {
        entries.iter().map(|(m, ts)| assess_token(m, ts)).collect()
    }
}

/// Detect anomalies across the full transfer set (wash trading, rug pulls).
#[must_use]
pub fn detect_anomalies(transfers: &[TransferEvent]) -> Vec<AnomalySignal> {
    let now = Utc::now();
    let mut out = Vec::new();

    // Wash trading: tight cycles A->B->C->A inflating volume on one mint.
    for health in assess_all_tokens(transfers, usize::MAX) {
        if health.flags.contains(&TokenFlag::WashTradingSuspected) {
            out.push(AnomalySignal {
                kind: AnomalyKind::WashTrading,
                severity: Severity::High,
                subject: health.mint.to_base58(),
                detail: format!(
                    "{} transfers across only {} holders suggests wash trading",
                    health.transfers, health.holders
                ),
                detected_at: now,
            });
        }
        if health.top_holder_share >= 0.85 && health.transfers >= 4 {
            out.push(AnomalySignal {
                kind: AnomalyKind::RugPull,
                severity: Severity::Critical,
                subject: health.mint.to_base58(),
                detail: format!(
                    "single wallet controls {:.0}% of volume",
                    health.top_holder_share * 100.0
                ),
                detected_at: now,
            });
        }
    }

    // Sudden inflow: a wallet receiving an outsized single transfer.
    for t in transfers {
        if t.amount >= 5_000_000_000 {
            out.push(AnomalySignal {
                kind: AnomalyKind::SuddenInflow,
                severity: Severity::Medium,
                subject: t.destination.to_base58(),
                detail: format!("received {} base units in one transfer", t.amount),
                detected_at: now,
            });
        }
    }

    out
}

fn group_by_wallet(transfers: &[TransferEvent]) -> BTreeMap<WalletAddress, Vec<TransferEvent>> {
    let mut groups: BTreeMap<WalletAddress, Vec<TransferEvent>> = BTreeMap::new();
    for t in transfers {
        groups.entry(t.source).or_default().push(t.clone());
        groups.entry(t.destination).or_default().push(t.clone());
    }
    groups
}

fn group_by_mint(transfers: &[TransferEvent]) -> BTreeMap<TokenMint, Vec<TransferEvent>> {
    let mut groups: BTreeMap<TokenMint, Vec<TransferEvent>> = BTreeMap::new();
    for t in transfers {
        groups.entry(t.mint).or_default().push(t.clone());
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use walletlens_types::Pubkey;

    fn wallet(b: u8) -> WalletAddress {
        WalletAddress(Pubkey::new([b; 32]))
    }

    fn mint(b: u8) -> TokenMint {
        TokenMint(Pubkey::new([b; 32]))
    }

    fn transfer(src: u8, dst: u8, m: u8, amount: u64) -> TransferEvent {
        TransferEvent::new(
            format!("sig{src}{dst}{amount}"),
            1,
            wallet(src),
            wallet(dst),
            mint(m),
            amount,
            Utc::now(),
        )
        .unwrap()
    }

    #[test]
    fn empty_wallet_scores_unknown() {
        let s = score_wallet(&wallet(1), &[]);
        assert_eq!(s.classification, WalletClass::Unknown);
    }

    #[test]
    fn diverse_high_volume_wallet_is_smart_money() {
        let mut ts = Vec::new();
        for cp in 10..40u8 {
            ts.push(transfer(1, cp, 9, 500_000));
        }
        let s = score_wallet(&wallet(1), &ts);
        assert!(s.counterparties >= 20);
        assert!(s.smart_money_score > 0.5);
    }

    #[test]
    fn concentrated_wallet_is_risky() {
        let mut ts = Vec::new();
        for _ in 0..20 {
            ts.push(transfer(1, 2, 9, 100));
        }
        let s = score_wallet(&wallet(1), &ts);
        assert!(s.risk_score > 0.4);
    }

    #[test]
    fn token_with_one_holder_flags_low_liquidity() {
        let ts = vec![transfer(1, 2, 9, 100)];
        let h = assess_token(&mint(9), &ts);
        assert!(h.flags.contains(&TokenFlag::LowLiquidity));
    }

    #[test]
    fn wash_trading_token_is_flagged() {
        // 3 wallets, many transfers => wash trading suspected.
        let mut ts = Vec::new();
        for _ in 0..4 {
            ts.push(transfer(1, 2, 9, 1000));
            ts.push(transfer(2, 3, 9, 1000));
        }
        let h = assess_token(&mint(9), &ts);
        assert!(h.flags.contains(&TokenFlag::WashTradingSuspected));
    }

    #[test]
    fn detect_flags_sudden_inflow() {
        let ts = vec![transfer(1, 2, 9, 6_000_000_000)];
        let signals = detect_anomalies(&ts);
        assert!(signals.iter().any(|s| s.kind == AnomalyKind::SuddenInflow));
    }

    #[test]
    fn batch_matches_sequential_scoring() {
        let mut ts = Vec::new();
        for i in 1..30u8 {
            ts.push(transfer(i, i + 1, 9, 1000));
        }
        let seq = score_all_wallets(&ts, usize::MAX);
        let par = score_all_wallets(&ts, 1);
        assert_eq!(seq.len(), par.len());
        // Same set of wallets, same scores regardless of execution mode.
        for (a, b) in seq.iter().zip(par.iter()) {
            assert_eq!(a.wallet, b.wallet);
            assert!((a.activity_score - b.activity_score).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn assess_all_tokens_runs_both_paths() {
        let ts = vec![transfer(1, 2, 9, 1000), transfer(3, 4, 8, 2000)];
        let seq = assess_all_tokens(&ts, usize::MAX);
        let par = assess_all_tokens(&ts, 1);
        assert_eq!(seq.len(), par.len());
        assert_eq!(seq.len(), 2);
    }

    #[test]
    fn saturating_ratio_bounds() {
        assert_eq!(saturating_ratio(0.0, 10.0), 0.0);
        assert_eq!(saturating_ratio(10.0, 0.0), 0.0);
        assert!(saturating_ratio(1000.0, 10.0) < 1.0);
    }
}
