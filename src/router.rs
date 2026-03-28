use crate::bfd::{BfdCommand, BfdEvent, BfdManager};
use crate::bgp::attributes::{AsPath, AsPathSegment, PathAttribute};
use crate::config::types::RouterConfig;
use crate::management::commands::{ManagementCommand, NeighborState, OperationalState};
use crate::management::server::{
    openrouter_v1::management_service_server::ManagementServiceServer, ManagementServer,
};
use crate::peer_manager::PeerManager;
use crate::rib::manager::{RibCommand, RibManager};
use crate::rpki::manager::{RpkiCommand, RpkiManager};
use crate::rpki::types::VrpTable;
use crate::session::{PeerCommand, PeerEvent};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use tokio::sync::mpsc;
use tonic::transport::Server;

pub(crate) struct Router {
    config: RouterConfig,
    config_path: std::path::PathBuf,
}

impl Router {
    pub(crate) fn new(config: RouterConfig, config_path: std::path::PathBuf) -> Self {
        Self {
            config,
            config_path,
        }
    }

    pub(crate) async fn run(self) {
        // ── FIB actor: NetlinkFib + FibSyncTask ──────────────────────────────
        // NetlinkFib must be constructed inside an async context (spawns Netlink connection task).
        // connected_prefixes in RouterConfig must list directly-connected subnets
        // (e.g., the /30 linking OpenRouter to each FRR peer) for next-hop
        // reachability validation to pass. Routes with unreachable next-hops are
        // excluded from the FIB with a warning log.
        let netlink_fib = crate::fib::netlink::NetlinkFib::new().expect(
            "Failed to open Netlink connection — is the process running with NET_ADMIN capability?",
        );
        let (fib_tx, fib_rx) = mpsc::channel::<crate::fib::FibCommand>(8);
        let fib_task = crate::fib::FibSyncTask::new(fib_rx, netlink_fib);
        tokio::spawn(fib_task.run());

        // ── V6 FIB actor: NetlinkFibV6 + FibSyncTaskV6 ──────────────────────
        let netlink_fib_v6 = crate::fib::netlink::NetlinkFibV6::new()
            .expect("Failed to open IPv6 Netlink connection — is the process running with NET_ADMIN capability?");
        let (fib_tx_v6, fib_rx_v6) = mpsc::channel::<crate::fib::FibCommandV6>(8);
        let fib_task_v6 = crate::fib::FibSyncTaskV6::new(fib_rx_v6, netlink_fib_v6);
        tokio::spawn(fib_task_v6.run());

        // ── RIB manager ──────────────────────────────────────────────────────
        let (rib_tx, rib_rx) = mpsc::channel::<RibCommand>(64);

        // ── RPKI manager (optional) ──────────────────────────────────────────
        // VrpTable is created unconditionally so RibManager always has the Arc,
        // but RpkiManager is only spawned when rpki_cache is configured.
        let vrp_table: Arc<tokio::sync::RwLock<VrpTable>> =
            Arc::new(tokio::sync::RwLock::new(VrpTable::new()));
        let rpki_cmd_tx: Option<mpsc::Sender<RpkiCommand>> =
            if let Some(ref cache_addr) = self.config.rpki_cache {
                let (rpki_tx, rpki_rx) = mpsc::channel::<RpkiCommand>(16);
                let rpki_mgr = RpkiManager::new(
                    cache_addr.clone(),
                    Arc::clone(&vrp_table),
                    rib_tx.clone(),
                    rpki_rx,
                );
                tokio::spawn(rpki_mgr.run());
                tracing::info!(cache = %cache_addr, "RPKI RTR client started");
                Some(rpki_tx)
            } else {
                tracing::info!("RPKI not configured — origin validation disabled");
                None
            };

        let rib_manager = RibManager::new(rib_rx, self.config.clone())
            .with_fib(fib_tx)
            .with_fib_v6(fib_tx_v6)
            .with_vrp_table(Arc::clone(&vrp_table));
        tokio::spawn(rib_manager.run());

        // ── Peer manager ─────────────────────────────────────────────────────
        let (peer_tx, mut peer_rx) = mpsc::channel::<PeerEvent>(64);
        let peer_manager = PeerManager::new(self.config.clone(), peer_tx).with_rib(rib_tx.clone());
        tokio::spawn(peer_manager.run());

        // ── BFD manager ──────────────────────────────────────────────────────
        let (bfd_cmd_tx, bfd_cmd_rx) = mpsc::channel::<BfdCommand>(32);
        let (bfd_event_tx, mut bfd_event_rx) = mpsc::channel::<BfdEvent>(32);
        match BfdManager::new(bfd_event_tx, bfd_cmd_rx).await {
            Ok(bfd_manager) => {
                // Send AddPeer for each peer with bfd=true
                for peer in &self.config.peers {
                    if peer.bfd {
                        let _ = bfd_cmd_tx.try_send(BfdCommand::AddPeer { addr: peer.address });
                    }
                }
                tokio::spawn(bfd_manager.run());
                tracing::info!("BFD manager started");
            }
            Err(e) => {
                tracing::warn!(error = %e, "BFD manager failed to start — BFD disabled (port 3784 may require CAP_NET_ADMIN)");
            }
        }

        // ── Management gRPC server ────────────────────────────────────────────
        // management_tx → Router event loop → RibManager / config store
        let (management_tx, mut management_rx) = mpsc::channel::<ManagementCommand>(32);
        let mgmt_server = ManagementServer::new(management_tx);
        let grpc_addr: std::net::SocketAddr = self
            .config
            .management_addr
            .as_deref()
            .unwrap_or("[::]:50051")
            .parse()
            .expect("invalid management_addr — must be a valid socket address like [::]:50051");
        let rib_tx_for_grpc = rib_tx.clone();
        tokio::spawn(async move {
            tracing::info!(addr = %grpc_addr, "gRPC management server starting");
            let reflection = tonic_reflection::server::Builder::configure()
                .register_encoded_file_descriptor_set(
                    crate::management::server::openrouter_v1::FILE_DESCRIPTOR_SET,
                )
                .build_v1()
                .expect("failed to build gRPC reflection service");
            if let Err(e) = Server::builder()
                .add_service(reflection)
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
        let mut saved_config = self.config.clone(); // snapshot of last-saved/loaded config for diff
        let config_path = self.config_path.clone();

        // Track peer session states for operational state queries.
        struct PeerRuntimeState {
            session_state: String,
            negotiated_hold_time_secs: u32,
            /// RFC 9003: last received shutdown reason from peer Cease NOTIFICATION.
            last_shutdown_reason: Option<String>,
            /// RFC 9234: BGP Role the peer advertised in its OPEN message (None if not advertised).
            peer_bgp_role: Option<crate::config::types::BgpRole>,
        }
        let mut peer_states: HashMap<IpAddr, PeerRuntimeState> = current_config
            .peers
            .iter()
            .map(|p| {
                (
                    p.address,
                    PeerRuntimeState {
                        session_state: "Idle".to_string(),
                        negotiated_hold_time_secs: 0,
                        last_shutdown_reason: None,
                        peer_bgp_role: None,
                    },
                )
            })
            .collect();

        // Track active peer session command senders for BFD-triggered teardowns.
        // Populated from PeerEvent::SessionEstablished, cleared on PeerEvent::SessionDown.
        let mut peer_cmd_txs: HashMap<IpAddr, mpsc::Sender<PeerCommand>> = HashMap::new();

        // ── Router event loop ─────────────────────────────────────────────────
        loop {
            tokio::select! {
                Some(event) = peer_rx.recv() => {
                    match event {
                        PeerEvent::SessionEstablished { peer_addr, negotiated_hold_time, peer_open, cmd_tx } => {
                            tracing::info!(?peer_addr, "session established (Router coordinator)");
                            // RFC 9234: extract the BGP Role the peer advertised in its OPEN capabilities.
                            let peer_bgp_role = peer_open.capabilities.iter().find_map(|c| match c {
                                crate::bgp::capabilities::Capability::BgpRole(r) => Some(*r),
                                _ => None,
                            });
                            peer_states.insert(peer_addr.ip(), PeerRuntimeState {
                                session_state: "Established".to_string(),
                                negotiated_hold_time_secs: negotiated_hold_time.as_secs() as u32,
                                last_shutdown_reason: None,
                                peer_bgp_role,
                            });
                            peer_cmd_txs.insert(peer_addr.ip(), cmd_tx);
                        }
                        PeerEvent::SessionDown { peer_addr, reason, shutdown_reason } => {
                            tracing::info!(?peer_addr, ?reason, "session down (Router coordinator)");
                            // Preserve last_shutdown_reason from previous session if new one is None
                            let prev_shutdown_reason = peer_states.get(&peer_addr.ip())
                                .and_then(|s| s.last_shutdown_reason.clone());
                            peer_states.insert(peer_addr.ip(), PeerRuntimeState {
                                session_state: "Idle".to_string(),
                                negotiated_hold_time_secs: 0,
                                last_shutdown_reason: shutdown_reason.or(prev_shutdown_reason),
                                peer_bgp_role: None, // cleared on session down
                            });
                            peer_cmd_txs.remove(&peer_addr.ip());
                            let _ = rib_tx.try_send(RibCommand::PeerDown { peer: peer_addr, reason });
                        }
                        PeerEvent::UpdateReceived { peer_addr, update } => {
                            // UPDATE is already forwarded to RibManager directly by peer_session_task.
                            tracing::debug!(?peer_addr, nlri_count = update.nlri.len(), "UPDATE received (Router coordinator observer)");
                        }
                        PeerEvent::SessionCmdTxUpdated { .. } => {
                            // Handled by PeerManager internally; Router coordinator does not need it.
                        }
                    }
                }
                Some(event) = bfd_event_rx.recv() => {
                    match event {
                        BfdEvent::Down(peer_ip) => {
                            tracing::warn!(%peer_ip, "BFD session down — sending NOTIFICATION Cease BFD Down (subcode 10)");
                            if let Some(cmd_tx) = peer_cmd_txs.get(&peer_ip) {
                                if let Err(e) = cmd_tx.try_send(PeerCommand::BfdShutdown) {
                                    tracing::error!(%peer_ip, error = %e, "failed to send BfdShutdown to peer session");
                                }
                            } else {
                                tracing::debug!(%peer_ip, "BFD Down but no active session — peer may already be down");
                            }
                        }
                        BfdEvent::Up(peer_ip) => {
                            tracing::info!(%peer_ip, "BFD session up");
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
                            // Diff BFD peers before updating current_config
                            for peer in &new_config.peers {
                                let was_bfd = current_config.peers.iter()
                                    .find(|p| p.address == peer.address)
                                    .map(|p| p.bfd)
                                    .unwrap_or(false);
                                if peer.bfd && !was_bfd {
                                    let _ = bfd_cmd_tx.try_send(BfdCommand::AddPeer { addr: peer.address });
                                } else if !peer.bfd && was_bfd {
                                    let _ = bfd_cmd_tx.try_send(BfdCommand::RemovePeer { addr: peer.address });
                                }
                                // admin_down changes
                                let was_admin_down = current_config.peers.iter()
                                    .find(|p| p.address == peer.address)
                                    .map(|p| p.admin_down)
                                    .unwrap_or(false);
                                if peer.admin_down && !was_admin_down {
                                    let _ = bfd_cmd_tx.try_send(BfdCommand::AdminDown { addr: peer.address });
                                } else if !peer.admin_down && was_admin_down {
                                    let _ = bfd_cmd_tx.try_send(BfdCommand::AdminUp { addr: peer.address });
                                }
                            }
                            // Peers removed from config: remove BFD sessions too
                            for old_peer in &current_config.peers {
                                if old_peer.bfd && !new_config.peers.iter().any(|p| p.address == old_peer.address) {
                                    let _ = bfd_cmd_tx.try_send(BfdCommand::RemovePeer { addr: old_peer.address });
                                }
                            }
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
                        ManagementCommand::SoftReconfigIn { peer_addr, reply_tx } => {
                            // Relay to RibManager which checks capability and sends ROUTE-REFRESH
                            match rib_tx_for_grpc.send(RibCommand::SoftReconfigIn { peer_addr, reply_tx }).await {
                                Ok(()) => {}
                                Err(e) => {
                                    tracing::error!("SoftReconfigIn: RibManager channel error: {e}");
                                    // reply_tx was moved into the send; can't reply on error
                                }
                            }
                        }
                        ManagementCommand::SaveConfig { reply_tx } => {
                            use crate::config::persistence::save_config;
                            match save_config(&current_config, &config_path) {
                                Ok(()) => {
                                    saved_config = current_config.clone();
                                    tracing::info!(path = %config_path.display(), "config saved");
                                    let _ = reply_tx.send(Ok(()));
                                }
                                Err(e) => {
                                    let msg = format!("save failed: {e}");
                                    tracing::error!(%msg);
                                    let _ = reply_tx.send(Err(msg));
                                }
                            }
                        }
                        ManagementCommand::ShowDiff { reply_tx } => {
                            use crate::config::persistence::config_diff;
                            match config_diff(&saved_config, &current_config) {
                                Ok(diff) => {
                                    let _ = reply_tx.send(Ok(diff));
                                }
                                Err(e) => {
                                    let _ = reply_tx.send(Err(format!("diff failed: {e}")));
                                }
                            }
                        }
                        ManagementCommand::ReloadConfig { reply_tx } => {
                            use crate::config::persistence::load_config;
                            match load_config(&config_path) {
                                Ok(new_config) => {
                                    tracing::info!("ReloadConfig: applying config from disk");
                                    saved_config = new_config.clone();
                                    current_config = new_config.clone();
                                    // Apply via SoftReconfig to update RIB/peers without session restart
                                    match rib_tx_for_grpc.send(RibCommand::SoftReconfig { new_config }).await {
                                        Ok(()) => {
                                            tracing::info!("ReloadConfig: SoftReconfig sent to RibManager");
                                            let _ = reply_tx.send(Ok(()));
                                        }
                                        Err(e) => {
                                            let msg = format!("RibManager channel error: {e}");
                                            tracing::error!(%msg, "ReloadConfig failed");
                                            let _ = reply_tx.send(Err(msg));
                                        }
                                    }
                                }
                                Err(e) => {
                                    let msg = format!("reload failed: {e}");
                                    tracing::error!(%msg);
                                    let _ = reply_tx.send(Err(msg));
                                }
                            }
                        }
                        ManagementCommand::GetBfdPeers { reply_tx } => {
                            let (bfd_reply_tx, bfd_reply_rx) = tokio::sync::oneshot::channel();
                            let _ = bfd_cmd_tx.try_send(BfdCommand::GetPeers { reply_tx: bfd_reply_tx });
                            tokio::spawn(async move {
                                match bfd_reply_rx.await {
                                    Ok(peers) => { let _ = reply_tx.send(peers); }
                                    Err(_) => { let _ = reply_tx.send(vec![]); }
                                }
                            });
                        }
                        ManagementCommand::ShutdownPeerWithReason { peer_addr, reason, reply_tx } => {
                            // Find the peer's active session command sender and send ShutdownWithReason
                            if let Some(cmd_tx) = peer_cmd_txs.get(&peer_addr.ip()) {
                                match cmd_tx.try_send(PeerCommand::ShutdownWithReason(reason)) {
                                    Ok(()) => { let _ = reply_tx.send(Ok(())); }
                                    Err(e) => {
                                        let msg = format!("failed to send shutdown to peer {}: {}", peer_addr, e);
                                        tracing::error!(%msg);
                                        let _ = reply_tx.send(Err(msg));
                                    }
                                }
                            } else {
                                let msg = format!("peer {} has no active session", peer_addr);
                                tracing::warn!(%msg);
                                let _ = reply_tx.send(Err(msg));
                            }
                        }
                        ManagementCommand::GetRpkiState { reply_tx } => {
                            use crate::rpki::manager::{RpkiCommand, RpkiState};
                            if let Some(ref tx) = rpki_cmd_tx {
                                let (state_tx, state_rx) = tokio::sync::oneshot::channel();
                                let _ = tx.send(RpkiCommand::GetState { reply_tx: state_tx }).await;
                                match state_rx.await {
                                    Ok(state) => { let _ = reply_tx.send(state); }
                                    Err(_) => {
                                        let _ = reply_tx.send(RpkiState {
                                            connection_state: "error".to_string(),
                                            vrp_count: 0, session_id: 0, last_serial: 0, stale: false,
                                        });
                                    }
                                }
                            } else {
                                let _ = reply_tx.send(crate::rpki::manager::RpkiState {
                                    connection_state: "not-configured".to_string(),
                                    vrp_count: 0, session_id: 0, last_serial: 0, stale: false,
                                });
                            }
                        }
                        ManagementCommand::GetOperationalState { reply_tx } => {
                            // Query Loc-RIB from RibManager via oneshot
                            let (loc_rib_tx, loc_rib_rx) = tokio::sync::oneshot::channel();
                            let _ = rib_tx_for_grpc.send(RibCommand::GetLocRib { reply_tx: loc_rib_tx }).await;
                            let loc_rib_entries = loc_rib_rx.await.unwrap_or_default();

                            // Query per-peer GR state from RibManager via oneshot
                            let (gr_tx, gr_rx) = tokio::sync::oneshot::channel();
                            let _ = rib_tx_for_grpc.send(RibCommand::GetGrState { reply_tx: gr_tx }).await;
                            let gr_states = gr_rx.await.unwrap_or_default();

                            // Count prefixes per peer (by next-hop)
                            let mut prefixes_per_peer: HashMap<Ipv4Addr, u64> = HashMap::new();
                            for (_prefix, route) in &loc_rib_entries {
                                if let Some(nh) = route.next_hop() {
                                    *prefixes_per_peer.entry(nh).or_default() += 1;
                                }
                            }

                            let ops = OperationalState {
                                neighbors: current_config.peers.iter().map(|p| {
                                    let runtime = peer_states.get(&p.address);
                                    let state = runtime.map(|r| r.session_state.clone())
                                        .unwrap_or_else(|| "Idle".to_string());
                                    let hold_time = runtime.map(|r| r.negotiated_hold_time_secs).unwrap_or(0);
                                    let prefixes = if let IpAddr::V4(v4) = p.address {
                                        prefixes_per_peer.get(&v4).copied().unwrap_or(0)
                                    } else {
                                        0
                                    };
                                    let peer_sock = std::net::SocketAddr::new(p.address, 179);
                                    let (gr_state, stale_count, stalepath_remaining) = gr_states
                                        .get(&peer_sock)
                                        .cloned()
                                        .unwrap_or_else(|| ("not_capable".to_string(), 0, 0));
                                    // RFC 9234: locally configured BGP Role for this peer.
                                    let bgp_role_str = p.bgp_role
                                        .map(|r| format!("{:?}", r).to_lowercase())
                                        .unwrap_or_default();
                                    // RFC 9234: BGP Role the peer advertised in its OPEN (from runtime state).
                                    let peer_bgp_role_str = runtime
                                        .and_then(|r| r.peer_bgp_role)
                                        .map(|r| format!("{:?}", r).to_lowercase())
                                        .unwrap_or_default();
                                    NeighborState {
                                        peer_address: p.address.to_string(),
                                        session_state: state,
                                        prefixes_received: prefixes,
                                        negotiated_hold_time: hold_time,
                                        stale_route_count: stale_count,
                                        stalepath_timer_remaining: stalepath_remaining,
                                        gr_state,
                                        tcp_md5_enabled: p.password.is_some(),
                                        last_shutdown_reason: runtime.and_then(|r| r.last_shutdown_reason.clone()),
                                        bgp_role: bgp_role_str,
                                        peer_bgp_role: peer_bgp_role_str,
                                    }
                                }).collect(),
                                loc_rib: loc_rib_entries.into_iter().map(|(prefix, route)| {
                                    let nh = route.next_hop()
                                        .map(|ip| ip.to_string())
                                        .unwrap_or_default();
                                    let as_path = format_as_path(&route.attributes);
                                    let local_pref = route.local_pref();
                                    let rpki_validity = route.rpki_validity.to_string();
                                    (prefix.to_string(), nh, as_path, local_pref, rpki_validity)
                                }).collect(),
                                selection_deferral_time: current_config.selection_deferral_time.unwrap_or(360),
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

/// Format AS_PATH attributes as a clean string like "65001 65002".
fn format_as_path(attributes: &[PathAttribute]) -> String {
    for attr in attributes {
        if let PathAttribute::AsPath(AsPath(segments)) = attr {
            let asns: Vec<String> = segments
                .iter()
                .flat_map(|seg| match seg {
                    AsPathSegment::Sequence(asns) => {
                        asns.iter().map(|a| a.to_string()).collect::<Vec<_>>()
                    }
                    AsPathSegment::Set(asns) => vec![format!(
                        "{{{}}}",
                        asns.iter()
                            .map(|a| a.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )],
                })
                .collect();
            return asns.join(" ");
        }
    }
    String::new()
}
