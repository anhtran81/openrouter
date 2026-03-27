mod bfd;
mod bgp;
mod config;
mod decision;
mod fib;
mod gr_state;
mod management;
mod policy;
mod rib;
mod session;
mod gtsm;
mod peer_manager;
mod router;
mod tcp_md5;
mod rpki;

use anyhow::{Context, Result};
use clap::Parser;
use tokio::signal::unix::{signal, SignalKind};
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
    let config_path = cli.config.clone();
    let mut config: config::types::RouterConfig = config::persistence::load_config(&config_path)
        .with_context(|| format!("failed to load config from {:?}", config_path))?;

    // Validate TCP-MD5 passwords (RFC 2385 / TCP_MD5SIG_MAXKEYLEN = 80 bytes)
    // Note: persistence::load_config also validates passwords, but we keep this
    // for clear error messages at startup for the running config.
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

    // RFC 4724 §4.1: detect graceful restart (state file written by previous instance on shutdown).
    let is_restarting = gr_state::detect_restart();
    config.is_restarting = is_restarting;

    tracing::info!(local_as = config.local_as, router_id = %config.router_id, is_restarting, "openrouter starting");

    // Set up SIGTERM and ctrl-c handlers: write GR state file before exiting.
    let mut sigterm = signal(SignalKind::terminate())
        .context("failed to register SIGTERM handler")?;

    tokio::select! {
        _ = router::Router::new(config, config_path).run() => {
            tracing::info!("router exited normally");
        }
        _ = tokio::signal::ctrl_c() => {
            tracing::info!("received ctrl-c, writing GR state file");
            gr_state::write_restart_state();
        }
        _ = sigterm.recv() => {
            tracing::info!("received SIGTERM, writing GR state file");
            gr_state::write_restart_state();
        }
    }

    Ok(())
}
