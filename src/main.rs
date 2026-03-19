mod bgp;
mod config;
mod decision;
mod fib;
mod management;
mod policy;
mod rib;
mod session;
mod peer_manager;
mod router;

use anyhow::{Context, Result};
use clap::Parser;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
struct Cli {
    #[arg(short, long, default_value = "openrouter.toml")]
    config: std::path::PathBuf,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let cli = Cli::parse();
    let config_str = std::fs::read_to_string(&cli.config)
        .with_context(|| format!("failed to read config file {:?}", cli.config))?;
    let config: config::types::RouterConfig = toml::from_str(&config_str)
        .context("failed to parse config")?;

    tracing::info!(local_as = config.local_as, router_id = %config.router_id, "openrouter starting");
    router::Router::new(config).run().await;
    Ok(())
}
