# WalletLens — Self-Evaluation

A candid assessment of this implementation against the workspace's production-grade Rust
engineering guidelines. Each row states **what** the guideline asks, **where** WalletLens
satisfies it, and an honest note on **limits**.

Legend: ✅ fully addressed · 🟡 addressed with a documented limitation · ⬜ intentionally
out of scope (with rationale).

> **What this project headlines.** WalletLens is the *intelligence & AI* member of the set.
> Its distinctive slices are: a **`rayon`-parallel batch-scoring engine** with an honest
> sequential/parallel crossover (benchmarked), and a **generative-AI anomaly explainer that
> degrades gracefully** — a deterministic heuristic by default, an optional LLM behind a
> feature flag, and an automatic fallback to the heuristic on *any* model failure so the
> network is never on the critical path. It consumes token-transfer events and emits scored
> wallets, token-health assessments, and explained anomalies over GraphQL.

---

## 1. Design, SOLID, type-safety (guidelines 1, 10, 13, 14, 22, 23)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | **Hexagonal layering**: `walletlens-core` defines the ports (`TransferStore`, `EventSink`, `IntelligenceEventStream`) and the `IntelligenceEngine`; adapters live in `walletlens-infra`, `walletlens-ai`, and `walletlens-api`. The domain has **zero** web/db deps; dependencies point inward. |
| ✅ | **Make-illegal-states-unrepresentable**: validated newtypes `Pubkey` (32 bytes), `WalletAddress`, `TokenMint`; `TransferEvent::new` rejects a bad signature (`InvalidEvent::BadId`), a self-transfer (`SelfTransfer`), and a zero amount (`ZeroAmount`). `WalletClass`, `TokenFlag`, `AnomalyKind`, and `Severity` enums make every category explicit. |
| ✅ | **DIP**: the engine depends on `Arc<dyn TransferStore>` and `Arc<dyn EventSink>`; the API depends on `Arc<dyn AnomalyExplainer>` and `Arc<dyn IntelligenceEventStream>`, all injected at the composition root. |
| ✅ | **ISP / small interfaces**: each port is single-purpose; `mockall::automock` generates doubles for `TransferStore` and `EventSink`. |
| ✅ | **Generics with bounds**: `IntelligenceEngine<C: Clock = SystemClock>`, `RateLimiter<C: Clock>`, and `CircuitBreaker<C: Clock>` are generic over the clock so tests inject a `ManualClock`. |
| ✅ | `#![forbid(unsafe_code)]` in **every** crate. |

## 2. Architecture: events, CQRS, Saga, composability (guidelines 2, 9, 21)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | **CQRS**: the write path is `ingestTransfers` (mutation → `IntelligenceEngine::ingest`); the read path is `walletScore` / `topSmartMoney` / `tokenHealth` / `anomalies` / `intelligenceStats` / `explainAnomaly` queries. Commands and queries use distinct types over a shared read model. |
| ✅ | **Event-driven**: every recompute publishes typed `IntelligenceEvent`s (`WalletScored`, `TokenAssessed`, `AnomalyDetected`) through the `EventSink` port, fanned out to live subscribers — the seam where a real broker (Kafka/NATS) drops in. |
| ✅ | **Composability**: swapping `SimTransferSource` for a real GeyserIndex feed, `MemoryTransferStore` for `PgTransferStore`, or `HeuristicExplainer` for `LlmExplainer` is a one-line change at the composition root because each satisfies the same port/trait. |
| 🟡 | A full Saga is not central here (no multi-step distributed write to compensate). The graceful-degradation path (LLM → heuristic) is the analogous compensating behavior. The Saga pattern is showcased in the sibling **GeyserIndex** project. |

## 3. Partitioning & sharding (guideline 3)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | `PgTransferStore` (feature `postgres`) makes `transfers` `PARTITION BY RANGE (slot)` with a seed partition `transfers_p0` and secondary indexes on `source`, `destination`, and `mint`, so old slot ranges detach/archive independently and writes spread across partitions. The DDL ships in [`migrations/0001_init.sql`](migrations/0001_init.sql). |
| 🟡 | The default runtime uses the in-memory store; Postgres is feature-gated and uses **runtime** `sqlx` (not compile-time macros) so the crate builds without a live `DATABASE_URL`. Amounts are stored as `TEXT` to avoid a `rust_decimal` dependency; cross-node sharding by slot range is the documented next step. |

## 4–5. Resilience (guidelines 4, 5)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | **Inbound rate limiting**: a token-bucket `RateLimiter` on an injectable `Clock` sheds ingest floods → `CoreError::Throttled`. |
| ✅ | **Timeout + retry**: the LLM call is wrapped in `with_timeout` and a jittered `RetryPolicy` (equal jitter, no `rand` crate) with bounded attempts. |
| ✅ | **Circuit breaker**: a `Closed → Open → HalfOpen` `CircuitBreaker` is provided for flaky downstreams. |
| ✅ | **Graceful degradation (headline)**: the AI advisor falls back to the deterministic heuristic on **any** failure — disabled, timeout, network, or decode error — so the model is never on the critical path. |
| ✅ | **GraphQL DoS guard**: `limit_depth(12)` + `limit_complexity(512)`. **Graceful shutdown** on Ctrl-C / SIGTERM. |

## 6, 20. Error handling & edge cases (guidelines 6, 20)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | **`thiserror` in libraries, `anyhow` in the binary.** `InvalidEvent`, `PortError`, `CoreError`, and `AiError` are typed enums; each exposes a stable `const fn code()` for machine-readable error reporting. |
| ✅ | **No `unwrap`/`expect`/`panic!` on runtime paths** — only in tests and `const` invariants. Every fallible boundary returns `Result`. |
| ✅ | **Edge cases covered**: empty transfer sets score `Unknown`/empty health; idempotent stores dedup on `signature:source:destination`; self-transfers and zero amounts are rejected at construction; the rate limiter and breaker handle exhaustion explicitly. |

## 7. GraphQL over REST (guideline 7)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | A single `async-graphql` schema over `axum` exposes **6 queries, 1 mutation, and 2 subscriptions** — well past the five-endpoint threshold — with anti-corruption view types (`WalletScoreView`, `TokenHealthView`, `AnomalyView`, …) that keep domain types out of the wire contract. A Playground is served at `/graphql`; subscriptions over WebSocket at `/graphql/ws`. |

## 8. Test coverage (guideline 8)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | **95+ tests** across unit, integration, and property layers: `proptest` for scoring invariants, `mockall` for the ports, an end-to-end pipeline test that drives the simulator through the engine and asserts the wash-trading + rug-pull patterns are detected, and live HTTP route tests via `tower`'s `oneshot`. See the table in the README. |
| 🟡 | Coverage is meaningful and broad but not line-measured in CI; a `cargo llvm-cov` gate is the documented next step. |

## 9. Modular, reusable components (guideline 9)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | `walletlens-resilience` (clock, timeout, retry, breaker, limiter) and `walletlens-types` are I/O-free and reusable verbatim across the workspace's other services. The scoring functions are pure and composable. |

## 10. Third-party crates (guideline 11)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | Uses the workspace's canonical stack: `tokio`, `async-graphql`, `axum`/`tower-http`, `sqlx`, `rayon`, `dashmap`/`parking_lot`, `tracing`/`metrics`, `reqwest`, `clap`/`dotenvy`, `thiserror`/`anyhow`, `serde`, and `mockall`/`proptest`/`criterion`. Versions are declared once in `[workspace.dependencies]`. |

## 11. Generative & Agentic AI (guideline 12) — **headline**

| ✅/🟡 | Evidence |
|---|---|
| ✅ | The `AnomalyExplainer` port turns the most severe anomaly into an `Explanation { summary, recommended_action, confidence }`. `HeuristicExplainer` is deterministic and always available; `LlmExplainer` (feature `llm`) calls an OpenAI-compatible chat endpoint with a structured response format, a timeout, and bounded retries, then **falls back to the heuristic on any failure**. The `analyze` command and the `explainAnomaly` query both exercise it live. |
| 🟡 | This is a *generative* AI integration (explanations), not a full agentic loop with tool-calling; the port is shaped so an agent executor could slot in behind it. |

## 12. Generics (guideline 14)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | Clock-generic engine, limiter, and breaker; generic helper combinators (`retry_if`, `with_timeout`) bounded by `Future`/closure traits. |

## 13. Anchor framework (guideline 15)

| ✅/🟡 | Evidence |
|---|---|
| ⬜ | Out of scope: WalletLens is an off-chain analytics service, not an on-chain program. On-chain Anchor work is showcased in the workspace's Solana program projects (OxDEX, KernelFlow). |

## 14. README with diagrams, TOC, test results (guideline 16-equivalent)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | The [README](README.md) has a table of contents, four Mermaid diagrams (architecture, anomaly flow, AI fallback, plus the layout table), the **real** `analyze` output, a complexity table, and a per-crate test-results table. |

## 15. Tokio runtime (guideline 16)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | The server, ingest path, and AI calls run on `tokio`; the CPU-bound scoring runs on `rayon` so it never blocks the async executor. |

## 16. Parallel / batch processing (guidelines 17, 18) — **headline**

| ✅/🟡 | Evidence |
|---|---|
| ✅ | `score_all_wallets` / `assess_all_tokens` batch the work and can fan out with `rayon`'s `par_iter` once the workload reaches `parallel_threshold` (default 256), staying sequential below it. The crossover is **benchmarked honestly** in `benches/scoring_bench.rs` — and the benchmark candidly shows the sequential path winning at the tested sizes (grouping dominates; per-group work is tiny), which is *why* the conservative default and the sequential default are correct. The parallel path is retained for when per-wallet work grows. Ingest recomputes scores in one batch. |

## 17. Observability (guideline 19)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | Structured `tracing` (compact or JSON, `RUST_LOG`-filtered), Prometheus metrics at `/metrics` (incl. `walletlens_graphql_requests_total`), `/health/live` + `/health/ready` probes, and a `monitoring/prometheus.yml` scrape config. |

## 18. Composable, extensible architecture (guideline 21)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | Ports-and-adapters throughout; feature flags (`llm`, `postgres`) toggle adapters without touching the domain; the simulator and real feeds are interchangeable. |

## 19. Type-system constraints (guidelines 22, 23)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | Newtypes + smart constructors push invariants to compile time; `Severity` is `Ord` so "most severe" is a `max`; `Explanation` drops `Eq` honestly because it carries an `f64` confidence. |

## 20. Benchmarks & complexity (guideline 24)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | `criterion` benchmark for the scoring hot path; Big-O time/space table in the README; the parallel crossover is measured rather than assumed. |

## 21. CI/CD (guideline 25)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | [`.github/workflows/ci.yml`](.github/workflows/ci.yml): `fmt --check`, `clippy --workspace --all-targets --all-features -D warnings`, `test --all-features`, and a `cargo audit` job. |

## 22. Docker (guideline 26)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | Multi-stage [`Dockerfile`](Dockerfile) (build on `rust:1.89-slim-bookworm`, run on `debian:bookworm-slim` as a non-root user) and a [`docker-compose.yml`](docker-compose.yml) with `monitoring` (Prometheus) and `storage` (Postgres) profiles. |

## 23. Postman collection (guideline 27)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | [`postman/WalletLens.postman_collection.json`](postman/WalletLens.postman_collection.json) covers the ingest mutation, every query, the `anomalyAlerts` subscription handshake, and the operational `/health` + `/metrics` endpoints, parameterized by a `baseUrl` variable. |

## 24. Self-evaluation (guideline 28)

| ✅/🟡 | Evidence |
|---|---|
| ✅ | This document. |

---

### Honest summary

WalletLens is **production-grade in structure and behavior** for its scope. Its standout
contributions to the three-project set are the **`rayon`-parallel scoring engine with a
benchmarked crossover** and the **gracefully-degrading generative-AI anomaly explainer**.
Documented limitations — feature-gated runtime `sqlx`, generative (not fully agentic) AI,
and meaningful-but-not-line-measured coverage — are deliberate scoping choices, each with a
clear next step, and none compromise the soundness of what ships.
