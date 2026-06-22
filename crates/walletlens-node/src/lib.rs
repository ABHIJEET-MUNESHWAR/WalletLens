//! # walletlens-node
//!
//! The composition root for WalletLens. It wires the in-memory (or Postgres)
//! adapters into the [`IntelligenceEngine`](walletlens_core::IntelligenceEngine),
//! serves the GraphQL API over `axum` (HTTP + WebSocket subscriptions, health
//! probes, Prometheus metrics), and exposes a CLI with two subcommands:
//!
//! - `serve` — run the API server;
//! - `analyze` — drive the deterministic transfer simulator through the engine
//!   and print an intelligence report (optionally with an AI explanation).

#![forbid(unsafe_code)]

pub mod analyze;
pub mod config;
pub mod startup;
pub mod telemetry;
