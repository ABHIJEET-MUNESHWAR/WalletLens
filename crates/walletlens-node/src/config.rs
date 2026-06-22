//! Command-line interface and argument types for the WalletLens node.

use clap::{Args, Parser, Subcommand, ValueEnum};

/// AI-powered on-chain wallet & token intelligence node.
#[derive(Debug, Parser)]
#[command(name = "walletlens-node", version, about, long_about = None)]
pub struct Cli {
    /// Emit logs as JSON instead of human-readable text.
    #[arg(
        long,
        global = true,
        env = "WALLETLENS_LOG_JSON",
        default_value_t = false
    )]
    pub log_json: bool,

    /// Subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Top-level node commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Serve the GraphQL intelligence API over HTTP (queries, mutations, subscriptions).
    Serve(ServeArgs),
    /// Drive the deterministic transfer simulator through the engine and print a report.
    Analyze(AnalyzeArgs),
}

/// Which anomaly explainer backend to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum Advisor {
    /// Deterministic templates, no network (always available).
    #[default]
    Heuristic,
    /// LLM-backed with heuristic fallback (requires the `llm` build feature).
    Llm,
}

/// Arguments for the `serve` command.
#[derive(Debug, Clone, Args)]
pub struct ServeArgs {
    /// Address to bind.
    #[arg(long, env = "WALLETLENS_HOST", default_value = "127.0.0.1")]
    pub host: String,

    /// Port to bind.
    #[arg(long, env = "WALLETLENS_PORT", default_value_t = 8080)]
    pub port: u16,

    /// Capacity of the broadcast channel backing live subscriptions.
    #[arg(long, env = "WALLETLENS_EVENT_CAPACITY", default_value_t = 1_024)]
    pub event_capacity: usize,

    /// Anomaly explainer backend.
    #[arg(long, value_enum, env = "WALLETLENS_ADVISOR", default_value_t = Advisor::Heuristic)]
    pub advisor: Advisor,
}

impl Default for ServeArgs {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8080,
            event_capacity: 1_024,
            advisor: Advisor::Heuristic,
        }
    }
}

/// Arguments for the `analyze` command.
#[derive(Debug, Clone, Args)]
pub struct AnalyzeArgs {
    /// Number of retail transfers to simulate.
    #[arg(long, default_value_t = 60)]
    pub retail: u32,

    /// Number of smart-money transfers to simulate.
    #[arg(long, default_value_t = 30)]
    pub smart_money: u32,

    /// Number of wash-trading cycles to simulate (each is 3 transfers).
    #[arg(long, default_value_t = 8)]
    pub wash_cycles: u32,

    /// Include a rug-pull dump pattern.
    #[arg(long, default_value_t = true)]
    pub rug_pull: bool,

    /// Anomaly explainer backend.
    #[arg(long, value_enum, default_value_t = Advisor::Heuristic)]
    pub advisor: Advisor,
}

impl Default for AnalyzeArgs {
    fn default() -> Self {
        Self {
            retail: 60,
            smart_money: 30,
            wash_cycles: 8,
            rug_pull: true,
            advisor: Advisor::Heuristic,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn defaults_are_populated() {
        let serve = ServeArgs::default();
        assert_eq!(serve.port, 8080);
        assert_eq!(serve.event_capacity, 1_024);
        let analyze = AnalyzeArgs::default();
        assert_eq!(analyze.retail, 60);
        assert!(analyze.rug_pull);
    }

    #[test]
    fn parses_serve_with_flags() {
        let cli = Cli::try_parse_from(["walletlens-node", "serve", "--port", "9090"]).unwrap();
        match cli.command {
            Command::Serve(a) => assert_eq!(a.port, 9090),
            _ => panic!("expected serve"),
        }
    }

    #[test]
    fn parses_analyze_with_advisor() {
        let cli = Cli::try_parse_from([
            "walletlens-node",
            "analyze",
            "--wash-cycles",
            "3",
            "--advisor",
            "llm",
        ])
        .unwrap();
        match cli.command {
            Command::Analyze(a) => {
                assert_eq!(a.wash_cycles, 3);
                assert_eq!(a.advisor, Advisor::Llm);
            }
            _ => panic!("expected analyze"),
        }
    }
}
