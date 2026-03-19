use crate::config::types::RouterConfig;
use crate::management::commands::{ManagementCommand, OperationalState};
use crate::management::server::{ManagementServer, openrouter_v1::management_service_server::ManagementServiceServer};
use crate::peer_manager::PeerManager;
use crate::rib::manager::{RibCommand, RibManager};
use crate::session::PeerEvent;
use tokio::sync::mpsc;
use tonic::transport::Server;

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

        // ── Management gRPC server ────────────────────────────────────────────
        // management_tx → Router event loop → RibManager / config store
        let (management_tx, mut management_rx) = mpsc::channel::<ManagementCommand>(32);
        let mgmt_server = ManagementServer::new(management_tx);
        let grpc_addr: std::net::SocketAddr = self.config.management_addr
            .as_deref()
            .unwrap_or("[::]:50051")
            .parse()
            .expect("invalid management_addr — must be a valid socket address like [::]:50051");
        let rib_tx_for_grpc = rib_tx.clone();
        tokio::spawn(async move {
            tracing::info!(addr = %grpc_addr, "gRPC management server starting");
            if let Err(e) = Server::builder()
                .add_service(ManagementServiceServer::new(mgmt_server))
                .serve(grpc_addr)
                .await
            {
                tracing::error!(error = %e, "gRPC management server stopped");
            }
        });

        // Shared config store — updated by EditConfig handler.
        // The Router event loop is the sole writer so a plain clone suffices.
        let mut current_config = self.config.clone();

        // ── Router event loop ─────────────────────────────────────────────────
        loop {
            tokio::select! {
                Some(event) = peer_rx.recv() => {
                    match event {
                        PeerEvent::SessionEstablished { peer_addr, .. } => {
                            tracing::info!(?peer_addr, "session established (Router coordinator)");
                            // PeerUp with real cmd_tx is sent by PeerManager.handle_peer_event;
                            // Router coordinator only observes the event here.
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
                Some(cmd) = management_rx.recv() => {
                    match cmd {
                        ManagementCommand::GetConfig { reply_tx } => {
                            let _ = reply_tx.send(current_config.clone());
                        }
                        ManagementCommand::EditConfig { new_config, reply_tx } => {
                            tracing::info!("EditConfig received — applying soft reconfig");
                            current_config = new_config.clone();
                            // Trigger soft reconfiguration in RibManager — no sessions torn down
                            match rib_tx_for_grpc.send(RibCommand::SoftReconfig { new_config }).await {
                                Ok(()) => {
                                    tracing::info!("SoftReconfig sent to RibManager");
                                    let _ = reply_tx.send(Ok(()));
                                }
                                Err(e) => {
                                    let msg = format!("RibManager channel error: {e}");
                                    tracing::error!(%msg, "EditConfig failed");
                                    let _ = reply_tx.send(Err(msg));
                                }
                            }
                        }
                        ManagementCommand::GetOperationalState { reply_tx } => {
                            // Query Loc-RIB from RibManager via oneshot
                            let (loc_rib_tx, loc_rib_rx) = tokio::sync::oneshot::channel();
                            let _ = rib_tx_for_grpc.send(RibCommand::GetLocRib { reply_tx: loc_rib_tx }).await;
                            let loc_rib_entries = loc_rib_rx.await.unwrap_or_default();
                            let ops = OperationalState {
                                neighbors: current_config.peers.iter().map(|p| {
                                    (p.address.to_string(), "Unknown".to_string(), 0u64)
                                }).collect(),
                                loc_rib: loc_rib_entries.into_iter().map(|(prefix, route)| {
                                    let nh = route.next_hop()
                                        .map(|ip| ip.to_string())
                                        .unwrap_or_default();
                                    let as_path = format!("{:?}", route.attributes);
                                    (prefix.to_string(), nh, as_path)
                                }).collect(),
                            };
                            let _ = reply_tx.send(ops);
                        }
                    }
                }
                else => break,
            }
        }
    }
}
