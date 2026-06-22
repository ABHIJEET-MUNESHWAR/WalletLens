//! Binary entry point: parse the CLI, init telemetry, and dispatch.

use anyhow::Result;
use clap::Parser;

use walletlens_node::config::{Cli, Command};
use walletlens_node::{analyze, startup, telemetry};

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    let cli = Cli::parse();
    telemetry::init_tracing(cli.log_json);

    match cli.command {
        Command::Serve(args) => startup::run_server(args).await,
        Command::Analyze(args) => analyze::run_analyze(&args).await,
    }
}
