# WalletLens

**AI-powered, real-time on-chain wallet & token intelligence for Solana.**

[![CI](https://github.com/ABHIJEET-MUNESHWAR/WalletLens/actions/workflows/ci.yml/badge.svg)](https://github.com/ABHIJEET-MUNESHWAR/WalletLens/actions/workflows/ci.yml)
[![Stars](https://img.shields.io/github/stars/ABHIJEET-MUNESHWAR/WalletLens?style=flat)](https://github.com/ABHIJEET-MUNESHWAR/WalletLens/stargazers)
[![Issues](https://img.shields.io/github/issues/ABHIJEET-MUNESHWAR/WalletLens)](https://github.com/ABHIJEET-MUNESHWAR/WalletLens/issues)
[![Last commit](https://img.shields.io/github/last-commit/ABHIJEET-MUNESHWAR/WalletLens)](https://github.com/ABHIJEET-MUNESHWAR/WalletLens/commits)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.89%2B-orange.svg)](https://www.rust-lang.org)

WalletLens ingests token-transfer events, scores wallets and token health on a
**`rayon`-parallel** analytics engine, flags anomalies (wash trading, rug pulls,
sudden inflows), and explains the most severe ones in plain English through a
**generative-AI advisor that degrades gracefully** to deterministic heuristics
when no model is configured or reachable. Everything is served over a single
**GraphQL** endpoint (queries, mutations, and live subscriptions).

It is the intelligence layer in a three-project Solana data stack:

| Project | Role | Headline |
|---|---|---|
| **SolDecoders** | Instruction/account decoders | Zero-copy, type-safe decoding |
| **GeyserIndex** | Geyser → decode → reorg-safe index | Reorg-safe streaming ingestion |
| **WalletLens** *(this repo)* | On-chain intelligence + AI | **Parallel scoring + AI anomaly explainer** |

---

## Table of contents

- [Why WalletLens](#why-walletlens)
- [Architecture](#architecture)
- [Workspace layout](#workspace-layout)
- [The analytics engine](#the-analytics-engine)
  - [Wallet scoring](#wallet-scoring)
  - [Token health](#token-health)
  - [Anomaly detection](#anomaly-detection)
  - [Parallel batch scoring (the headline)](#parallel-batch-scoring-the-headline)
- [The AI advisor](#the-ai-advisor)
- [GraphQL API](#graphql-api)
- [Running it](#running-it)
  - [Analyze (one-shot simulator)](#analyze-one-shot-simulator)
  - [Serve (GraphQL API)](#serve-graphql-api)
  - [Docker](#docker)
- [Configuration](#configuration)
- [Observability](#observability)
- [Resilience](#resilience)
- [Complexity & performance](#complexity--performance)
- [Testing](#testing)
- [Design principles](#design-principles)

---

## Why WalletLens

Real-time Solana analytics has two hard parts: **doing the math fast enough** as
events stream in, and **turning signals into something a human or automated
system can act on**. WalletLens focuses on both:

- **Fast math.** Scoring is a set of pure functions over transfer slices. Batch
  scoring fans out across CPU cores with `rayon` once the workload is large
  enough to pay for the threads, and stays sequential below that crossover.
- **Actionable output.** Anomalies carry a severity and a subject; the AI
  advisor turns the most severe one into a summary plus a recommended action.
  The model is **never on the critical path** — any failure falls back to a
  deterministic heuristic explanation.

## Architecture

WalletLens is a Cargo workspace following a **hexagonal (ports & adapters)**
layout. The domain core depends on nothing but `walletlens-types`; all I/O lives
behind traits (`TransferStore`, `EventSink`, `IntelligenceEventStream`) that
adapters implement. Dependencies always point inward.

```mermaid
flowchart TD
    subgraph Edge
        CLI[CLI serve and analyze]
        GQL[GraphQL over axum]
        SIM[Deterministic simulator]
    end

    subgraph Composition
        NODE[walletlens-node]
    end

    subgraph Domain
        CORE[walletlens-core engine and scoring]
        TYPES[walletlens-types]
        RES[walletlens-resilience]
    end

    subgraph Adapters
        INFRA[walletlens-infra store and sink]
        AI[walletlens-ai advisor]
        API[walletlens-api schema]
    end

    CLI --> NODE
    GQL --> API
    SIM --> NODE
    NODE --> CORE
    NODE --> INFRA
    NODE --> API
    NODE --> AI
    API --> CORE
    AI --> TYPES
    CORE --> TYPES
    CORE --> RES
    INFRA --> CORE
    INFRA --> TYPES
```

**Ports (defined in `walletlens-core`):**

- `TransferStore` — persist and query transfers (in-memory or Postgres).
- `EventSink` — publish `IntelligenceEvent`s (write side of subscriptions).
- `IntelligenceEventStream` — subscribe to the live event stream (read side).

**Adapters (in `walletlens-infra`):**

- `MemoryTransferStore` — indexed, idempotent in-memory store.
- `PgTransferStore` — Postgres store with a **range-partitioned** `transfers`
  table (behind the `postgres` feature).
- `BroadcastEventSink` — a `tokio::broadcast` fan-out used as **both** the engine
  sink and the subscription stream.
- `SimTransferSource` — a deterministic (no-RNG) feed that reproduces retail,
  smart-money, wash-trading, and rug-pull patterns for tests and demos.

## Workspace layout

| Crate | Layer | Responsibility | I/O deps |
|---|---|---|---|
| `walletlens-types` | Domain | Newtypes, events, scores, anomalies, errors | none |
| `walletlens-resilience` | Domain | Clock, timeout, retry, circuit breaker, rate limiter | none |
| `walletlens-core` | Domain | Scoring, anomaly detection, the `IntelligenceEngine` and ports | none |
| `walletlens-ai` | Adapter | `AnomalyExplainer` (heuristic + optional LLM) | `reqwest` (feature `llm`) |
| `walletlens-infra` | Adapter | In-memory + Postgres stores, broadcast sink, simulator | `sqlx` (feature `postgres`) |
| `walletlens-api` | Adapter | `async-graphql` schema, resolvers, anti-corruption views | none |
| `walletlens-node` | Composition | CLI, `axum` server, telemetry, `analyze` report, benches | full stack |

## The analytics engine

All scoring lives in `walletlens-core::scoring` as **pure, deterministic
functions** — no I/O, no hidden clocks. This makes every score reproducible and
trivially testable, and lets the batch entry points parallelize freely.

### Wallet scoring

For each wallet, transfers it participates in are aggregated into three scores in
`0.0..=1.0`:

| Score | Intuition | Formula sketch |
|---|---|---|
| `activity_score` | How busy the wallet is | `n / (n + 25)` |
| `smart_money_score` | Meaningful volume spread across many counterparties | `0.6 * vol/(vol+5e6) + 0.4 * parties/(parties+12)` |
| `risk_score` | Activity funneled through very few counterparties + ring-like cycling | `0.5 * concentration + 0.5 * ring_pressure` |

A wallet is then classified as `SmartMoney`, `Whale`, `Bot`, `Suspicious`,
`Retail`, or `Unknown` based on those scores and its largest single transfer.

### Token health

Per mint, WalletLens computes holder count, total volume, and the busiest
sender's **share of total outflow** (`top_holder_share`) — the meaningful signal
for a rug pull, since it captures one wallet dumping supply. Tokens are flagged
`HighConcentration`, `WashTradingSuspected`, or `LowLiquidity`, and given a
`health_score` that rewards many holders and low concentration.

### Anomaly detection

```mermaid
flowchart LR
    T[Transfer set] --> A[assess_all_tokens]
    A -->|top_holder_share over 0.85 and 4+ transfers| RP[RugPull critical]
    A -->|6+ transfers across 3 or fewer holders| WT[WashTrading high]
    T -->|single transfer over 5e9 base units| SI[SuddenInflow medium]
    RP --> S[AnomalySignal]
    WT --> S
    SI --> S
```

Each `AnomalySignal` carries a `kind`, a `Severity` (Low → Critical), the
`subject` (wallet or mint address), a human-readable `detail`, and a timestamp.

### Parallel batch scoring (the headline)

`score_all_wallets` and `assess_all_tokens` group transfers by participant and
score each group. When the number of groups reaches
`IntelligenceConfig::parallel_threshold` (default **256**), the work *can* fan
out across CPU cores with `rayon`'s `par_iter`; below the threshold it stays
sequential to avoid thread-pool overhead. The crossover is **benchmarked
honestly** in `crates/walletlens-node/benches/scoring_bench.rs`, and the result
is instructive:

| Workload | Sequential | `rayon` parallel |
|---|---:|---:|
| 64 wallets | ~9.9 µs | ~1.9 ms |
| 2048 wallets | ~542 µs | ~2.9 ms |

For *this* workload the **sequential path wins at every tested size** — grouping
dominates and the per-group scoring is only a few arithmetic operations, so
`rayon`'s task-dispatch overhead is far larger than the work it parallelizes.
That is exactly why the default `parallel_threshold` is conservative and the
sequential path is the default: **parallelism is not free, and the benchmark
proves when it does not pay.** The parallel path is retained because the
crossover moves dramatically once per-wallet work grows (richer features,
windowed history, graph walks) — at which point flipping the threshold is a
one-line change with the benchmark to justify it. Measuring this rather than
assuming it is the point.

```bash
cargo bench -p walletlens-node
```

## The AI advisor

The `AnomalyExplainer` port turns the most severe anomaly into an
`Explanation { summary, recommended_action, confidence }`. Two implementations:

- **`HeuristicExplainer`** (default, always available) — deterministic,
  template-based explanations per anomaly kind. No network, no dependencies.
- **`LlmExplainer`** (feature `llm`) — calls an OpenAI-compatible chat endpoint
  with a timeout and bounded retries, and **falls back to the heuristic on any
  failure** (disabled, network error, timeout, decode error). The model is never
  on the critical path.

```mermaid
flowchart TD
    SIG[Top anomaly signal] --> MODE{advisor}
    MODE -->|heuristic| H[HeuristicExplainer template]
    MODE -->|llm and feature on| L[LlmExplainer]
    L -->|timeout, retry, then success| OUT[Explanation]
    L -->|any failure| H
    H --> OUT
```

Select the backend with `--advisor heuristic|llm` (and build with
`--features llm` to enable the model path).

## GraphQL API

WalletLens exposes a single GraphQL endpoint — chosen over REST because the
surface is naturally graph-shaped and exceeds five operations:

**Queries**

- `apiVersion`
- `walletScore(address)`
- `topSmartMoney(limit)`
- `tokenHealth(mint)`
- `anomalies`
- `intelligenceStats`
- `explainAnomaly(subject)` — runs the AI advisor on the matching anomaly

**Mutations**

- `ingestTransfers(transfers)` — validate, store, recompute, and emit events

**Subscriptions**

- `intelligenceEvents` — every event the engine publishes
- `anomalyAlerts` — filtered to anomaly events only

The schema enforces a depth limit of 12 and a complexity limit of 512. A
GraphQL Playground is served at `/graphql`; the WebSocket endpoint is
`/graphql/ws`.

## Running it

### Analyze (one-shot simulator)

Drive the deterministic simulator through the engine and print a report —
including a live AI explanation of the top anomaly:

```bash
cargo run -p walletlens-node -- analyze
```

Real output:

```text
WalletLens analysis report
==========================
transfers ingested : 118
distinct wallets   : 115  mints: 3

Top smart money:
  1. 4vJ9JU1bJJE96FWSJKvHsmmFADCg4gpZQff4P3bkLKi  smart=0.778 risk=0.159 class=retail (30 transfers, 30 counterparties)
  2. LbUiWL3xVV8hTFYBVdbTNrpDo41NKS6o3LHHuDzjfcY  smart=0.680 risk=0.386 class=whale (4 transfers, 3 counterparties)
  3. QWmroo4YnnMqYW3cnxWkFdaTxGD3P7vMSzwMHGbUzwF  smart=0.630 risk=0.500 class=whale (2 transfers, 1 counterparties)
  4. 8qbHbw2BbbTHBW1sbeqakYXVKRQM8Ne7pLK7m6CVfeR  smart=0.514 risk=0.667 class=retail (16 transfers, 2 counterparties)
  5. CktRuQ2mttgRGkXJtyksdKHjUdc2C4TgDzyB98oEzy8  smart=0.514 risk=0.667 class=retail (16 transfers, 2 counterparties)

Anomalies (4 total):
  [critical] rug_pull on EWn7dE93GeQJu72WEkEmC5MZpm5FhiJzkcJEf1xpRdWP — single wallet controls 100% of volume
  [high] wash_trading on EahQmXc3rwhY3CH1g3ZgUx8L4vHTNmzpK1xtiQ1RAxq6 — 24 transfers across only 3 holders suggests wash trading
  [critical] rug_pull on Eechuq54TEzmBHXX7Ltbmpu6K5Vf3qgdsRdYmn41vJ9o — single wallet controls 100% of volume
  [medium] sudden_inflow on QWmroo4YnnMqYW3cnxWkFdaTxGD3P7vMSzwMHGbUzwF — received 6000000000 base units in one transfer

AI explanation of the top anomaly:
  Mint Eechuq54TEzmBHXX7Ltbmpu6K5Vf3qgdsRdYmn41vJ9o shows rug-pull characteristics: a single wallet controls the overwhelming majority of volume and is dumping. — Alert holders, freeze automated buys for this mint, and snapshot the liquidity position immediately.
```

### Serve (GraphQL API)

```bash
cargo run -p walletlens-node -- serve --port 8080
# Playground:    http://127.0.0.1:8080/graphql
# Subscriptions: ws://127.0.0.1:8080/graphql/ws
# Health:        /health/live, /health/ready
# Metrics:       /metrics  (Prometheus)
```

### Docker

```bash
docker build -t walletlens .
docker run --rm -p 8080:8080 walletlens                 # serves the API
docker compose up                                       # node only
docker compose --profile monitoring up                  # + Prometheus
docker compose --profile storage up                     # + Postgres
```

## Configuration

All flags have environment-variable equivalents (so the container needs no
arguments):

| Flag | Env var | Default | Meaning |
|---|---|---|---|
| `--log-json` | `WALLETLENS_LOG_JSON` | `false` | JSON logs |
| `--host` | `WALLETLENS_HOST` | `127.0.0.1` | Bind address |
| `--port` | `WALLETLENS_PORT` | `8080` | Bind port |
| `--event-capacity` | `WALLETLENS_EVENT_CAPACITY` | `1024` | Subscription channel capacity |
| `--advisor` | `WALLETLENS_ADVISOR` | `heuristic` | `heuristic` or `llm` |

LLM settings (feature `llm`): `WALLETLENS_LLM_API_KEY`, `WALLETLENS_LLM_ENDPOINT`,
`WALLETLENS_LLM_MODEL`.

## Observability

- **Structured tracing** via `tracing` + `tracing-subscriber` (compact or JSON),
  filtered by `RUST_LOG` (default `info`).
- **Prometheus metrics** at `/metrics`, including
  `walletlens_graphql_requests_total`.
- **Health probes** at `/health/live` and `/health/ready` for orchestrators.
- A `prometheus.yml` scrape config ships under `monitoring/`.

## Resilience

`walletlens-resilience` provides the building blocks, all generic over a `Clock`
so behavior is deterministic in tests:

- **Rate limiting** — a token-bucket limiter guards `ingest` against floods.
- **Timeout + retry** — bounded retries with equal jitter wrap the LLM call.
- **Circuit breaker** — a `Closed → Open → HalfOpen` breaker is available for
  flaky downstreams.
- **Graceful degradation** — the AI advisor always falls back to heuristics.
- **Graceful shutdown** — the server drains on Ctrl-C / SIGTERM.

## Complexity & performance

Let `n` = transfers, `w` = distinct wallets, `m` = distinct mints.

| Operation | Time | Space | Notes |
|---|---|---|---|
| `score_wallet` | `O(n_w)` | `O(parties)` | over the wallet's own transfers |
| `assess_token` | `O(n_m)` | `O(holders)` | one pass per mint |
| `score_all_wallets` | `O(n + Σ n_w)` | `O(n)` | grouping + per-group scoring |
| Parallel scoring | `≈ O(work / cores)` past threshold | `O(n)` | `rayon` fan-out; only wins once per-group work is large (see benchmark) |
| `detect_anomalies` | `O(n + Σ n_m)` | `O(n)` | token pass + inflow scan |
| `MemoryTransferStore::save` | `O(k)` amortized | `O(n)` | indexed, idempotent |
| `by_wallet` / `by_mint` query | `O(result)` | `O(1)` | direct index lookup |

The Postgres store partitions `transfers` by `slot` range so large histories stay
prunable and queries hit a single partition.

## Testing

Run the full suite:

```bash
cargo test --workspace --all-features
```

Property tests (`proptest`) cover scoring invariants; `mockall` mocks the ports
for engine tests; an end-to-end pipeline test drives the simulator through the
engine and asserts that the known wash-trading and rug-pull patterns are
detected; HTTP tests exercise the live `axum` routes via `tower`'s `oneshot`.

| Crate | Tests | Focus |
|---|---:|---|
| `walletlens-types` | 18 | Newtype invariants, serde, error codes |
| `walletlens-resilience` | 13 | Timeout, retry, breaker, limiter (ManualClock) |
| `walletlens-core` | 26 | Scoring, anomalies, engine (mocked ports) |
| `walletlens-ai` | 6 (9 w/ `llm`) | Heuristic + LLM fallback |
| `walletlens-infra` | 12 + 2 | Store/sink + simulated pipeline |
| `walletlens-api` | 2 + 4 | Schema + GraphQL integration |
| `walletlens-node` | 12 | CLI, HTTP routes, analyze report |
| **Total** | **95+** | unit + integration + property |

Quality gates (enforced in CI):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test  --workspace --all-features
cargo audit --deny warnings
```

## Design principles

- **Make illegal states unrepresentable.** Addresses are newtypes over
  `[u8; 32]`; a `TransferEvent` cannot be constructed with a self-transfer, a
  zero amount, or a bad signature.
- **No panics on runtime paths.** Libraries return `thiserror` enums with stable
  `.code()`s; the binary uses `anyhow`. No `unwrap`/`expect` outside tests.
- **`#![forbid(unsafe_code)]`** in every crate.
- **The domain knows nothing about the web or the database.** Frameworks live
  only in adapter and composition crates.
- **Determinism where it matters.** The simulator and all scoring are RNG-free,
  and the engine/limiter are generic over a `Clock` for reproducible tests.

---

*Author: Abhijeet Ashok Muneshwar · License: Apache-2.0*
