use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use crate::config::types::{RouterConfig, PeerConfig};
use crate::rib::manager::RibCommand;
use crate::session::{PeerCommand, PeerEvent, peer_session_task};

// ============================================================================
// Collision resolution
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
pub enum CollisionOutcome {
    KeepThis,
    DumpThis,
}

/// RFC 4271 §6.8 collision resolution.
///
/// When two BGP peers simultaneously open connections, only one is kept.
/// The peer with the higher BGP Identifier wins.
/// If local ID wins: keep the outgoing connection (DumpThis if we're passive).
/// If peer ID wins: keep the incoming connection (DumpThis if we're outgoing).
pub fn resolve_collision(
    local_bgp_id: Ipv4Addr,
    peer_bgp_id: Ipv4Addr,
    is_outgoing: bool,
) -> CollisionOutcome {
    let local_u32 = u32::from(local_bgp_id);
    let peer_u32 = u32::from(peer_bgp_id);

    if local_u32 >= peer_u32 {
        // Local has higher or equal ID — local wins.
        // Keep outgoing (active) connection; dump passive (incoming).
        if is_outgoing {
            CollisionOutcome::KeepThis
        } else {
            CollisionOutcome::DumpThis
        }
    } else {
        // Peer has higher ID — peer wins.
        // Keep passive (incoming) connection; dump outgoing (active).
        if is_outgoing {
            CollisionOutcome::DumpThis
        } else {
            CollisionOutcome::KeepThis
        }
    }
}

// ============================================================================
// PeerManager
// ============================================================================

struct SessionHandle {
    cmd_tx: mpsc::Sender<PeerCommand>,
    peer_bgp_id: Option<Ipv4Addr>,
    is_outgoing: bool,
}

pub struct PeerManager {
    router_config: RouterConfig,
    peer_tx: mpsc::Sender<PeerEvent>,   // Router coordinator's event channel
    pm_event_tx: Option<mpsc::Sender<PeerEvent>>, // PeerManager's own event channel (set in run())
    sessions: HashMap<Ipv4Addr, SessionHandle>,
    rib_tx: Option<mpsc::Sender<RibCommand>>,
}

impl PeerManager {
    pub fn new(router_config: RouterConfig, peer_tx: mpsc::Sender<PeerEvent>) -> Self {
        Self {
            router_config,
            peer_tx,
            pm_event_tx: None, // initialized in run() before spawning session tasks
            sessions: HashMap::new(),
            rib_tx: None,
        }
    }

    /// Wire a RIB manager channel — call before `run()` to enable UPDATE forwarding.
    pub fn with_rib(mut self, rib_tx: mpsc::Sender<RibCommand>) -> Self {
        self.rib_tx = Some(rib_tx);
        self
    }

    /// Spawn one outgoing peer task per configured peer and start listening on port 179.
    pub async fn run(mut self) {
        // Create PeerManager's own event channel. Session tasks send events here;
        // PeerManager processes them (PeerUp wiring) and forwards to Router's peer_tx.
        let (pm_event_tx, mut pm_event_rx) = mpsc::channel::<PeerEvent>(64);
        self.pm_event_tx = Some(pm_event_tx);

        // Spawn outgoing peer tasks for all configured peers
        for peer_config in self.router_config.peers.clone() {
            self.spawn_peer(peer_config, None, true).await;
        }

        // Listen for incoming TCP connections on port 179
        let listener = match TcpListener::bind(("0.0.0.0", 179u16)).await {
            Ok(l) => l,
            Err(e) => {
                tracing::error!(error = %e, "failed to bind port 179 — incoming connections disabled");
                // Run without incoming listener (outgoing only)
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                }
            }
        };
        tracing::info!("PeerManager listening on port 179");

        loop {
            tokio::select! {
                accept_result = listener.accept() => {
                    match accept_result {
                        Ok((stream, peer_addr)) => {
                            let peer_ip = match peer_addr.ip() {
                                IpAddr::V4(ip) => ip,
                                _ => {
                                    tracing::warn!(?peer_addr, "rejected IPv6 connection (not supported in v1)");
                                    continue;
                                }
                            };
                            // Whitelist check: only accept from configured peer addresses
                            let peer_config = self.router_config.peers.iter()
                                .find(|p| p.address == peer_ip)
                                .cloned();
                            match peer_config {
                                None => {
                                    tracing::warn!(?peer_ip, "rejected TCP connection from unknown peer");
                                    // Drop stream — connection closes immediately
                                }
                                Some(config) => {
                                    self.spawn_peer(config, Some(stream), false).await;
                                }
                            }
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "accept error on port 179");
                        }
                    }
                }
                Some(event) = pm_event_rx.recv() => {
                    self.handle_peer_event(event).await;
                }
            }
        }
    }

    async fn spawn_peer(
        &mut self,
        config: PeerConfig,
        stream: Option<tokio::net::TcpStream>,
        is_outgoing: bool,
    ) {
        let (cmd_tx, cmd_rx) = mpsc::channel(16);
        let router_config = self.router_config.clone();
        // Session tasks send events to PeerManager's own channel (pm_event_tx), not directly to Router.
        // PeerManager processes them (PeerUp wiring) and forwards to Router's peer_tx.
        let pm_event_tx = self.pm_event_tx.clone()
            .expect("pm_event_tx must be set before spawn_peer is called");
        let peer_addr = config.address;

        let rib_tx = self.rib_tx.clone();

        if let Some(s) = stream {
            // Incoming connection — spawn session task directly
            tokio::spawn(peer_session_task(
                config,
                router_config,
                s,
                is_outgoing,
                pm_event_tx,
                cmd_tx.clone(),
                cmd_rx,
                rib_tx,
            ));
        } else {
            // Outgoing connection — connect with retry loop
            let addr: SocketAddr = SocketAddr::new(peer_addr.into(), 179);
            let cmd_tx_clone = cmd_tx.clone();
            tokio::spawn(async move {
                loop {
                    match tokio::net::TcpStream::connect(addr).await {
                        Ok(stream) => {
                            peer_session_task(
                                config.clone(),
                                router_config.clone(),
                                stream,
                                true,
                                pm_event_tx.clone(),
                                cmd_tx_clone.clone(),
                                cmd_rx,
                                rib_tx.clone(),
                            )
                            .await;
                            // Session ended — wait and retry
                            tracing::info!(?peer_addr, "session ended, retrying in 5s");
                            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                            // cmd_rx was consumed — we can't reuse it; break out
                            break;
                        }
                        Err(e) => {
                            tracing::warn!(?peer_addr, error = %e, "TCP connect failed, retrying in 30s");
                            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                        }
                    }
                }
            });
        }

        self.sessions.insert(
            peer_addr,
            SessionHandle {
                cmd_tx,
                peer_bgp_id: None,
                is_outgoing,
            },
        );
    }

    async fn handle_peer_event(&mut self, event: PeerEvent) {
        match event {
            PeerEvent::SessionEstablished {
                peer_addr,
                negotiated_hold_time,
                peer_open,
                cmd_tx,
            } => {
                tracing::info!(?peer_addr, ?negotiated_hold_time, "BGP session established");
                let peer_ip = match peer_addr.ip() {
                    IpAddr::V4(ip) => ip,
                    _ => {
                        // Still forward to Router even if IPv6
                        let _ = self.peer_tx.send(PeerEvent::SessionEstablished {
                            peer_addr,
                            negotiated_hold_time,
                            peer_open,
                            cmd_tx,
                        }).await;
                        return;
                    }
                };
                if let Some(handle) = self.sessions.get_mut(&peer_ip) {
                    handle.peer_bgp_id = Some(peer_open.bgp_id);
                }
                // Send real cmd_tx to RibManager so outbound UPDATEs reach the actual session task
                if let Some(ref rib_tx) = self.rib_tx {
                    let _ = rib_tx.try_send(RibCommand::PeerUp {
                        peer: peer_addr,
                        sender: cmd_tx.clone(),
                    });
                }
                // Forward event to Router coordinator for observation
                let _ = self.peer_tx.send(PeerEvent::SessionEstablished {
                    peer_addr,
                    negotiated_hold_time,
                    peer_open,
                    cmd_tx,
                }).await;
            }
            PeerEvent::SessionDown { peer_addr, reason } => {
                tracing::info!(?peer_addr, ?reason, "BGP session down");
                let _ = self.peer_tx.send(PeerEvent::SessionDown { peer_addr, reason }).await;
            }
            PeerEvent::UpdateReceived { peer_addr, update } => {
                // Router coordinator observes UpdateReceived; RIB is updated directly by peer_session_task
                let _ = self.peer_tx.send(PeerEvent::UpdateReceived { peer_addr, update }).await;
            }
        }
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_collision_local_higher_outgoing() {
        // local=10.0.0.2 > peer=10.0.0.1, outgoing=true → local wins → KeepThis
        let result = resolve_collision(
            "10.0.0.2".parse().unwrap(),
            "10.0.0.1".parse().unwrap(),
            true,
        );
        assert_eq!(result, CollisionOutcome::KeepThis);
    }

    #[test]
    fn test_collision_peer_higher_outgoing() {
        // local=10.0.0.1 < peer=10.0.0.2, outgoing=true → peer wins → DumpThis
        let result = resolve_collision(
            "10.0.0.1".parse().unwrap(),
            "10.0.0.2".parse().unwrap(),
            true,
        );
        assert_eq!(result, CollisionOutcome::DumpThis);
    }

    #[test]
    fn test_collision_local_higher_incoming() {
        // local=10.0.0.2 > peer=10.0.0.1, is_outgoing=false → local wins, dump passive → DumpThis
        let result = resolve_collision(
            "10.0.0.2".parse().unwrap(),
            "10.0.0.1".parse().unwrap(),
            false,
        );
        assert_eq!(result, CollisionOutcome::DumpThis);
    }

    #[test]
    fn test_collision_peer_higher_incoming() {
        // local=10.0.0.1 < peer=10.0.0.2, is_outgoing=false → peer wins, keep passive → KeepThis
        let result = resolve_collision(
            "10.0.0.1".parse().unwrap(),
            "10.0.0.2".parse().unwrap(),
            false,
        );
        assert_eq!(result, CollisionOutcome::KeepThis);
    }
}
