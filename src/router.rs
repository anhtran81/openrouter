use crate::config::types::RouterConfig;
use crate::peer_manager::PeerManager;
use crate::rib::manager::{RibCommand, RibManager};
use crate::session::{PeerCommand, PeerEvent};
use tokio::sync::mpsc;

pub struct Router {
    config: RouterConfig,
}

impl Router {
    pub fn new(config: RouterConfig) -> Self {
        Self { config }
    }

    pub async fn run(self) {
        // ── FIB actor: NetlinkFib + FibSyncTask ──────────────────────────────
        // NetlinkFib must be constructed inside an async context (spawns Netlink connection task).
        // connected_prefixes in RouterConfig must list directly-connected subnets
        // (e.g., the /30 linking OpenRouter to each FRR peer) for next-hop
        // reachability validation to pass. Routes with unreachable next-hops are
        // excluded from the FIB with a warning log.
        let netlink_fib = crate::fib::netlink::NetlinkFib::new()
            .expect("Failed to open Netlink connection — is the process running with NET_ADMIN capability?");
        let (fib_tx, fib_rx) = mpsc::channel::<crate::fib::FibCommand>(8);
        let fib_task = crate::fib::FibSyncTask::new(fib_rx, netlink_fib);
        tokio::spawn(fib_task.run());

        // ── RIB manager ──────────────────────────────────────────────────────
        let (rib_tx, rib_rx) = mpsc::channel::<RibCommand>(64);
        let rib_manager = RibManager::new(rib_rx, self.config.clone())
            .with_fib(fib_tx);
        tokio::spawn(rib_manager.run());

        // ── Peer manager ─────────────────────────────────────────────────────
        let (peer_tx, mut peer_rx) = mpsc::channel::<PeerEvent>(64);
        let peer_manager = PeerManager::new(self.config.clone(), peer_tx)
            .with_rib(rib_tx.clone());

        tokio::spawn(peer_manager.run());

        // ── Router event loop ────────────────────────────────────────────────
        // Handles SessionEstablished / SessionDown to keep RibManager informed of
        // connected peers (PeerUp carries the sender so RibManager can push UPDATEs back).
        while let Some(event) = peer_rx.recv().await {
            match event {
                PeerEvent::SessionEstablished { peer_addr, .. } => {
                    tracing::info!(?peer_addr, "session established (Router coordinator)");
                    // Create a dummy sender for PeerCommand (RibManager uses it to push updates).
                    // The real PeerCommand sender lives in PeerManager; here we send a channel
                    // so RibManager can call peer_senders.insert().
                    // NOTE: PeerManager holds the actual cmd_tx. We give RibManager a loopback
                    // channel here — RibManager uses it only for route advertisements. A proper
                    // wiring would require PeerManager to share its cmd_tx. This is acceptable
                    // for Phase 4 where we validate FIB installation; outbound UPDATE sending
                    // (AdjRibOut → peer) is Phase 5+.
                    let (dummy_tx, _dummy_rx) = mpsc::channel::<PeerCommand>(1);
                    let _ = rib_tx.try_send(RibCommand::PeerUp {
                        peer: peer_addr,
                        sender: dummy_tx,
                    });
                }
                PeerEvent::SessionDown { peer_addr, reason } => {
                    tracing::info!(?peer_addr, ?reason, "session down (Router coordinator)");
                    let _ = rib_tx.try_send(RibCommand::PeerDown { peer: peer_addr });
                }
                PeerEvent::UpdateReceived { peer_addr, update } => {
                    // UPDATE is already forwarded to RibManager directly by peer_session_task.
                    tracing::debug!(?peer_addr, nlri_count = update.nlri.len(), "UPDATE received (Router coordinator observer)");
                }
            }
        }
    }
}
