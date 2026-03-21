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
mod tcp_md5;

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

    // Validate TCP-MD5 passwords (RFC 2385 / TCP_MD5SIG_MAXKEYLEN = 80 bytes)
    for (i, peer) in config.peers.iter().enumerate() {
        if let Some(ref pw) = peer.password {
            if pw.is_empty() {
                anyhow::bail!(
                    "peer {} ({}) has empty password — remove the field or set a non-empty value",
                    i,
                    peer.address
                );
            }
            if pw.as_bytes().len() > 80 {
                anyhow::bail!(
                    "peer {} ({}) password exceeds 80 bytes (TCP_MD5SIG_MAXKEYLEN limit)",
                    i,
                    peer.address
                );
            }
        }
    }

    tracing::info!(local_as = config.local_as, router_id = %config.router_id, "openrouter starting");
    router::Router::new(config).run().await;
    Ok(())
}
