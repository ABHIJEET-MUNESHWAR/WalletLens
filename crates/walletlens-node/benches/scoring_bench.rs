//! Criterion benchmark for the batch wallet-scoring hot path.
//!
//! Compares sequential vs `rayon`-parallel scoring across workload sizes to
//! document the crossover point that `IntelligenceConfig::parallel_threshold`
//! controls. Run with `cargo bench -p walletlens-node`.

use chrono::Utc;
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};

use walletlens_core::scoring;
use walletlens_types::{Pubkey, TokenMint, TransferEvent, WalletAddress};

fn make_transfers(n: usize) -> Vec<TransferEvent> {
    let mint = TokenMint(Pubkey::new([9; 32]));
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let src = ((i % 250) + 1) as u8;
        let dst = ((i % 240) + 2) as u8;
        let source = WalletAddress(Pubkey::new([src; 32]));
        let destination = WalletAddress(Pubkey::new([dst; 32]));
        if source == destination {
            continue;
        }
        out.push(
            TransferEvent::new(
                format!("sig{i}"),
                1,
                source,
                destination,
                mint,
                1_000 + i as u64,
                Utc::now(),
            )
            .unwrap(),
        );
    }
    out
}

fn bench_scoring(c: &mut Criterion) {
    let mut group = c.benchmark_group("batch_wallet_scoring");
    for &size in &[64usize, 2_048] {
        let transfers = make_transfers(size);
        group.throughput(Throughput::Elements(size as u64));

        group.bench_with_input(BenchmarkId::new("sequential", size), &transfers, |b, t| {
            // usize::MAX threshold forces the sequential path.
            b.iter(|| scoring::score_all_wallets(t, usize::MAX));
        });

        group.bench_with_input(BenchmarkId::new("parallel", size), &transfers, |b, t| {
            // threshold 1 forces the rayon path.
            b.iter(|| scoring::score_all_wallets(t, 1));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_scoring);
criterion_main!(benches);
