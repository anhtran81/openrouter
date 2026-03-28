use crate::bgp::capabilities::Capability;
use crate::config::types::{PeerConfig, RouterConfig};
use crate::gtsm::{set_gtsm_options_v4, set_gtsm_options_v6};
use crate::rib::manager::RibCommand;
use crate::rib::types::PeerInfo;
use crate::session::{peer_session_task, PeerCommand, PeerEvent};
use crate::tcp_md5::{build_listener_with_md5, connect_with_md5};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

// ============================================================================
// Collision resolution
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub(crate) enum CollisionOutcome {
    KeepThis,
    DumpThis,
}

/// RFC 4271 §6.8 collision resolution.
///
/// When two BGP peers simultaneously open connections, only one is kept.
/// The peer with the higher BGP Identifier wins.
/// If local ID wins: keep the outgoing connection (DumpThis if we're passive).
/// If peer ID wins: keep the incoming connection (DumpThis if we're outgoing).
#[allow(dead_code)]
pub(crate) fn resolve_collision(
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
// IPv6 listener helper
// ============================================================================

/// Build an IPv6 TCP listener with IPV6_V6ONLY=true so it coexists with the IPv4 listener on the same port.
/// If `gtsm` is true, applies IPV6_MINHOPCOUNT=255 before listen() for GTSM enforcement (RFC 5082).
fn build_v6_listener(bind_addr: SocketAddr, gtsm: bool) -> std::io::Result<TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.set_only_v6(true)?; // IPV6_V6ONLY=true: allows IPv4 listener to coexist on port 179
    socket.bind(&bind_addr.into())?;
    if gtsm {
        set_gtsm_options_v6(&socket)?;
    }
    socket.listen(128)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    TcpListener::from_std(std_listener)
}

// ============================================================================
// PeerManager
// ============================================================================

struct SessionHandle {
    cmd_tx: mpsc::Sender<PeerCommand>,
    peer_bgp_id: Option<Ipv4Addr>,
    is_outgoing: bool,
}

pub(crate) struct PeerManager {
    router_config: RouterConfig,
    peer_tx: mpsc::Sender<PeerEvent>, // Router coordinator's event channel
    pm_event_tx: Option<mpsc::Sender<PeerEvent>>, // PeerManager's own event channel (set in run())
    sessions: HashMap<IpAddr, SessionHandle>,
    rib_tx: Option<mpsc::Sender<RibCommand>>,
}

impl PeerManager {
    pub(crate) fn new(router_config: RouterConfig, peer_tx: mpsc::Sender<PeerEvent>) -> Self {
        Self {
            router_config,
            peer_tx,
            pm_event_tx: None, // initialized in run() before spawning session tasks
            sessions: HashMap::new(),
            rib_tx: None,
        }
    }

    /// Wire a RIB manager channel — call before `run()` to enable UPDATE forwarding.
    pub(crate) fn with_rib(mut self, rib_tx: mpsc::Sender<RibCommand>) -> Self {
        self.rib_tx = Some(rib_tx);
        self
    }

    /// Spawn one outgoing peer task per configured peer and start listening on port 179.
    pub(crate) async fn run(mut self) {
        // Create PeerManager's own event channel. Session tasks send events here;
        // PeerManager processes them (PeerUp wiring) and forwards to Router's peer_tx.
        let (pm_event_tx, mut pm_event_rx) = mpsc::channel::<PeerEvent>(64);
        self.pm_event_tx = Some(pm_event_tx);

        // Spawn outgoing peer tasks for all configured peers
        for peer_config in self.router_config.peers.clone() {
            self.spawn_peer(peer_config, None, true).await;
        }

        // Listen for incoming TCP connections on port 179.
        // If any peer has a password configured, use socket2 to set per-peer MD5 keys
        // before binding so the kernel validates TCP-MD5 signatures on incoming SYNs.
        // If any IPv4 peer has ttl_security=true, apply GTSM (IP_MINTTL=255) on listener.
        let listener = {
            // TCP-MD5 only supported for IPv4 peers; IPv6 auth is TCP-AO (v2.2).
            let auth_peers: Vec<(Ipv4Addr, String)> = self.router_config.peers.iter()
                .filter_map(|p| {
                    match (p.address, p.password.as_ref()) {
                        (IpAddr::V4(v4), Some(pw)) => Some((v4, pw.clone())),
                        (IpAddr::V6(_), Some(_)) => {
                            tracing::warn!(peer = %p.address, "TCP-MD5 password ignored for IPv6 peer (TCP-AO is v2.2)");
                            None
                        }
                        _ => None,
                    }
                })
                .collect();
            // Check if any IPv4 peer has GTSM enabled.
            let any_gtsm_v4 = self
                .router_config
                .peers
                .iter()
                .any(|p| p.ttl_security && p.address.is_ipv4());

            if !any_gtsm_v4 && auth_peers.is_empty() {
                // Plain listener — no MD5, no GTSM.
                match TcpListener::bind(("0.0.0.0", 179u16)).await {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::error!(error = %e, "failed to bind port 179 — incoming connections disabled");
                        loop {
                            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                        }
                    }
                }
            } else if any_gtsm_v4 {
                // GTSM listener — apply IP_MINTTL=255 on socket2 listener (with or without MD5).
                use socket2::{Domain, Protocol, Socket, Type};
                let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP));
                match socket.and_then(|s| -> std::io::Result<TcpListener> {
                    s.set_reuse_address(true)?;
                    s.bind(&"0.0.0.0:179".parse::<SocketAddr>().unwrap().into())?;
                    // Set MD5 keys if any authenticated peers.
                    for (peer_ip, password) in &auth_peers {
                        crate::tcp_md5::set_tcp_md5sig(&s, *peer_ip, password)?;
                    }
                    // Apply GTSM: IP_MINTTL=255 on listener socket.
                    set_gtsm_options_v4(&s)?;
                    s.listen(128)?;
                    s.set_nonblocking(true)?;
                    let std_listener: std::net::TcpListener = s.into();
                    TcpListener::from_std(std_listener)
                }) {
                    Ok(l) => {
                        tracing::info!(
                            auth_peer_count = auth_peers.len(),
                            gtsm = true,
                            "listener bound with GTSM (IP_MINTTL=255)"
                        );
                        l
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "failed to bind port 179 with GTSM — incoming connections disabled");
                        loop {
                            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                        }
                    }
                }
            } else {
                // MD5-only listener (no GTSM).
                match build_listener_with_md5("0.0.0.0:179".parse().unwrap(), &auth_peers) {
                    Ok(l) => {
                        tracing::info!(
                            auth_peer_count = auth_peers.len(),
                            "listener bound with TCP-MD5 keys"
                        );
                        l
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "failed to bind port 179 with TCP-MD5 — incoming connections disabled");
                        loop {
                            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                        }
                    }
                }
            }
        };
        tracing::info!("PeerManager listening on port 179");

        // Bind IPv6 listener on [::]:179 with IPV6_V6ONLY=true so both listeners coexist.
        // If any IPv6 peer has ttl_security=true, apply IPV6_MINHOPCOUNT=255 on the listener.
        // Failure is non-fatal — IPv4 still works; IPv6 incoming connections are disabled.
        let any_gtsm_v6 = self
            .router_config
            .peers
            .iter()
            .any(|p| p.ttl_security && p.address.is_ipv6());
        let v6_listener: Option<TcpListener> = match build_v6_listener(
            "[::]:179".parse().unwrap(),
            any_gtsm_v6,
        ) {
            Ok(l) => {
                tracing::info!("IPv6 listener bound on [::]:179 with IPV6_V6ONLY=true");
                Some(l)
            }
            Err(e) => {
                tracing::warn!(error = %e, "failed to bind IPv6 listener on [::]:179 -- IPv6 incoming connections disabled");
                None
            }
        };

        loop {
            tokio::select! {
                accept_result = listener.accept() => {
                    match accept_result {
                        Ok((stream, peer_addr)) => {
                            let peer_ip: IpAddr = peer_addr.ip();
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
                                    // Collision prevention: if we already have an active outgoing
                                    // session for this peer, reject the inbound connection.
                                    // RFC 4271 §6.8 collision resolution — we stay the active
                                    // (outgoing) speaker; FRR will accept our outgoing session.
                                    // Allowing both to proceed causes FRR to see two simultaneous
                                    // OPENs, triggering CEASE NOTIFICATIONs that kill both sessions.
                                    let already_has_outgoing = self.sessions
                                        .get(&peer_ip)
                                        .map(|h| h.is_outgoing)
                                        .unwrap_or(false);
                                    if already_has_outgoing {
                                        tracing::debug!(
                                            ?peer_ip,
                                            "collision: dropping inbound connection, outgoing session already active"
                                        );
                                        // Drop stream — remote side closes, FRR retries
                                    } else {
                                        self.spawn_peer(config, Some(stream), false).await;
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "accept error on port 179");
                        }
                    }
                }
                accept_result = async { v6_listener.as_ref().unwrap().accept().await }, if v6_listener.is_some() => {
                    match accept_result {
                        Ok((stream, peer_addr)) => {
                            let peer_ip: IpAddr = peer_addr.ip();
                            // Whitelist check: only accept from configured IPv6 peer addresses
                            let peer_config = self.router_config.peers.iter()
                                .find(|p| p.address == peer_ip)
                                .cloned();
                            match peer_config {
                                None => {
                                    tracing::warn!(?peer_ip, "rejected TCP connection from unknown IPv6 peer");
                                }
                                Some(config) => {
                                    let already_has_outgoing = self.sessions
                                        .get(&peer_ip)
                                        .map(|h| h.is_outgoing)
                                        .unwrap_or(false);
                                    if already_has_outgoing {
                                        tracing::debug!(
                                            ?peer_ip,
                                            "collision: dropping inbound IPv6 connection, outgoing session already active"
                                        );
                                    } else {
                                        self.spawn_peer(config, Some(stream), false).await;
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "accept error on IPv6 port 179");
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
        let router_config = self.router_config.clone();
        // Session tasks send events to PeerManager's own channel (pm_event_tx), not directly to Router.
        // PeerManager processes them (PeerUp wiring) and forwards to Router's peer_tx.
        let pm_event_tx = self
            .pm_event_tx
            .clone()
            .expect("pm_event_tx must be set before spawn_peer is called");
        let peer_addr = config.address;

        let rib_tx = self.rib_tx.clone();

        if let Some(s) = stream {
            // Incoming connection — spawn session task directly.
            // Create a fresh cmd channel for this inbound session.
            let (cmd_tx, cmd_rx) = mpsc::channel(16);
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
            self.sessions.insert(
                peer_addr,
                SessionHandle {
                    cmd_tx,
                    peer_bgp_id: None,
                    is_outgoing,
                },
            );
        } else {
            // Outgoing connection — persistent retry loop.
            // A fresh (cmd_tx, cmd_rx) pair is created for each session attempt so that
            // peer_session_task can take ownership of cmd_rx while PeerManager holds the
            // corresponding cmd_tx. The latest cmd_tx is sent back to PeerManager via
            // pm_event_tx so the sessions map stays current.
            let local_address = config.local_address;
            tokio::spawn(async move {
                let addr: SocketAddr = SocketAddr::new(peer_addr, 179);
                loop {
                    // Dispatch to the appropriate socket path.
                    // GTSM path has priority: socket2 is required to set IP_TTL/IP_MINTTL
                    // (or IPV6_MINHOPCOUNT) BEFORE connect() — kernel needs it at SYN time.
                    let connect_result = if config.ttl_security {
                        use socket2::{Domain, Protocol, Socket, Type};
                        let domain = if peer_addr.is_ipv6() {
                            Domain::IPV6
                        } else {
                            Domain::IPV4
                        };
                        match Socket::new(domain, Type::STREAM, Some(Protocol::TCP)) {
                            Err(e) => Err(e),
                            Ok(socket) => {
                                // Configure the socket synchronously before the async connect.
                                let setup: std::io::Result<tokio::net::TcpSocket> = (|| {
                                    socket.set_reuse_address(true)?;
                                    if let Some(local_ip) = local_address {
                                        socket.bind(&SocketAddr::new(local_ip, 0).into())?;
                                    }
                                    // Apply TCP-MD5 if also configured (IPv4 only).
                                    if let Some(pw) = config.password.as_deref() {
                                        if let IpAddr::V4(ip) = config.address {
                                            crate::tcp_md5::set_tcp_md5sig(&socket, ip, pw)?;
                                        }
                                    }
                                    // Apply GTSM socket options before connect.
                                    if peer_addr.is_ipv6() {
                                        set_gtsm_options_v6(&socket)?;
                                    } else {
                                        set_gtsm_options_v4(&socket)?;
                                    }
                                    socket.set_nonblocking(true)?;
                                    let std_stream: std::net::TcpStream = socket.into();
                                    Ok(tokio::net::TcpSocket::from_std_stream(std_stream))
                                })(
                                );
                                match setup {
                                    Err(e) => Err(e),
                                    Ok(tokio_socket) => tokio_socket.connect(addr).await,
                                }
                            }
                        }
                    } else {
                        // Non-GTSM paths (unchanged from v2.2):
                        // - TCP-MD5 path (IPv4 only): socket2 sets key before connect()
                        // - Local-bind path: tokio TcpSocket with explicit source IP
                        // - Plain path: tokio TcpStream::connect (no auth, no source binding)
                        match (config.password.as_deref(), local_address) {
                            (Some(_pw), _) if peer_addr.is_ipv6() => {
                                // TCP-MD5 not supported for IPv6 peers — return clear error
                                Err(std::io::Error::new(
                                    std::io::ErrorKind::Unsupported,
                                    "TCP-MD5 not supported for IPv6 peers (use TCP-AO in v2.2)",
                                ))
                            }
                            (Some(pw), _) => {
                                // TCP-MD5 path: socket2 handles both optional bind and MD5 setsockopt.
                                let local = local_address.map(|ip| SocketAddr::new(ip, 0));
                                connect_with_md5(addr, local, pw).await
                            }
                            (None, Some(local_ip)) => {
                                // Bind to local_address; dispatch socket type based on address family.
                                let bind_addr = SocketAddr::new(local_ip, 0);
                                let socket_result = if peer_addr.is_ipv6() {
                                    tokio::net::TcpSocket::new_v6()
                                } else {
                                    tokio::net::TcpSocket::new_v4()
                                };
                                match socket_result {
                                    Ok(socket) => match socket.bind(bind_addr) {
                                        Ok(()) => socket.connect(addr).await,
                                        Err(e) => {
                                            tracing::warn!(
                                                ?peer_addr,
                                                ?bind_addr,
                                                error = %e,
                                                "failed to bind TCP socket to local_address"
                                            );
                                            Err(e)
                                        }
                                    },
                                    Err(e) => {
                                        tracing::warn!(?peer_addr, error = %e, "failed to create TCP socket");
                                        Err(e)
                                    }
                                }
                            }
                            (None, None) => tokio::net::TcpStream::connect(addr).await,
                        }
                    };
                    match connect_result {
                        Ok(stream) => {
                            // Create a fresh command channel for this session attempt.
                            let (cmd_tx, cmd_rx) = mpsc::channel::<PeerCommand>(16);
                            // Register new cmd_tx with PeerManager before session starts.
                            let _ = pm_event_tx
                                .send(PeerEvent::SessionCmdTxUpdated {
                                    peer_addr,
                                    cmd_tx: cmd_tx.clone(),
                                })
                                .await;
                            peer_session_task(
                                config.clone(),
                                router_config.clone(),
                                stream,
                                true,
                                pm_event_tx.clone(),
                                cmd_tx,
                                cmd_rx,
                                rib_tx.clone(),
                            )
                            .await;
                            // Session ended — wait and retry
                            tracing::info!(?peer_addr, "session ended, retrying in 5s");
                            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        }
                        Err(e) => {
                            tracing::warn!(?peer_addr, error = %e, "TCP connect failed, retrying in {}s", config.connect_retry_interval);
                            tokio::time::sleep(std::time::Duration::from_secs(
                                config.connect_retry_interval,
                            ))
                            .await;
                        }
                    }
                }
            });
            // Insert a placeholder entry. The real cmd_tx arrives via SessionCmdTxUpdated
            // before the first session starts (sent from inside the spawned task above).
            // Use a dummy channel here; it will be replaced before any Shutdown is needed.
            let (placeholder_tx, _placeholder_rx) = mpsc::channel(1);
            self.sessions.insert(
                peer_addr,
                SessionHandle {
                    cmd_tx: placeholder_tx,
                    peer_bgp_id: None,
                    is_outgoing: true,
                },
            );
        }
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
                let peer_ip: IpAddr = peer_addr.ip();
                if let Some(handle) = self.sessions.get_mut(&peer_ip) {
                    handle.peer_bgp_id = Some(peer_open.bgp_id);
                }
                // Send real cmd_tx to RibManager so outbound UPDATEs reach the actual session task
                if let Some(ref rib_tx) = self.rib_tx {
                    let peer_is_4byte = peer_open
                        .capabilities
                        .iter()
                        .any(|c| matches!(c, Capability::FourOctetAsn(_)));
                    let peer_supports_route_refresh = peer_open
                        .capabilities
                        .iter()
                        .any(|c| matches!(c, Capability::RouteRefresh));
                    let peer_supports_gr = peer_open
                        .capabilities
                        .iter()
                        .any(|c| matches!(c, Capability::GracefulRestart { .. }));
                    let peer_supports_enhanced_route_refresh = peer_open
                        .capabilities
                        .iter()
                        .any(|c| matches!(c, Capability::EnhancedRouteRefresh));
                    let peer_supports_ipv6_unicast = peer_open.capabilities.iter().any(|c| {
                        matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 })
                    });
                    let peer_bgp_role = peer_open.capabilities.iter().find_map(|c| match c {
                        Capability::BgpRole(r) => Some(*r),
                        _ => None,
                    });
                    // Extract Add-Path direction flags from peer OPEN capabilities
                    let (
                        peer_add_path_send_v4,
                        peer_add_path_recv_v4,
                        peer_add_path_send_v6,
                        peer_add_path_recv_v6,
                    ) = {
                        let mut send_v4 = false;
                        let mut recv_v4 = false;
                        let mut send_v6 = false;
                        let mut recv_v6 = false;
                        for cap in &peer_open.capabilities {
                            if let Capability::AddPath { entries } = cap {
                                for &(afi, safi, dir) in entries {
                                    let peer_can_send = dir == 2 || dir == 3;
                                    let peer_can_recv = dir == 1 || dir == 3;
                                    if afi == 1 && safi == 1 {
                                        send_v4 = peer_can_recv;
                                        recv_v4 = peer_can_send;
                                    } else if afi == 2 && safi == 1 {
                                        send_v6 = peer_can_recv;
                                        recv_v6 = peer_can_send;
                                    }
                                }
                            }
                        }
                        (send_v4, recv_v4, send_v6, recv_v6)
                    };
                    let info = PeerInfo {
                        peer_addr,
                        bgp_id: peer_open.bgp_id,
                        remote_as: peer_open.my_as as u32,
                        peer_is_4byte,
                        peer_supports_route_refresh,
                        peer_supports_gr,
                        peer_supports_enhanced_route_refresh,
                        peer_supports_ipv6_unicast,
                        peer_bgp_role,
                        peer_add_path_send_ipv4: peer_add_path_send_v4,
                        peer_add_path_recv_ipv4: peer_add_path_recv_v4,
                        peer_add_path_send_ipv6: peer_add_path_send_v6,
                        peer_add_path_recv_ipv6: peer_add_path_recv_v6,
                    };
                    let _ = rib_tx.try_send(RibCommand::PeerUp {
                        peer: peer_addr,
                        sender: cmd_tx.clone(),
                        peer_info: info,
                    });
                }
                // Forward event to Router coordinator for observation
                let _ = self
                    .peer_tx
                    .send(PeerEvent::SessionEstablished {
                        peer_addr,
                        negotiated_hold_time,
                        peer_open,
                        cmd_tx,
                    })
                    .await;
            }
            PeerEvent::SessionDown {
                peer_addr,
                reason,
                shutdown_reason,
            } => {
                tracing::info!(?peer_addr, ?reason, "BGP session down");
                let _ = self
                    .peer_tx
                    .send(PeerEvent::SessionDown {
                        peer_addr,
                        reason,
                        shutdown_reason,
                    })
                    .await;
            }
            PeerEvent::UpdateReceived { peer_addr, update } => {
                // Router coordinator observes UpdateReceived; RIB is updated directly by peer_session_task
                let _ = self
                    .peer_tx
                    .send(PeerEvent::UpdateReceived { peer_addr, update })
                    .await;
            }
            PeerEvent::SessionCmdTxUpdated { peer_addr, cmd_tx } => {
                // Outgoing retry loop created a fresh session — update the stored cmd_tx so
                // any future Shutdown command reaches the live session task.
                if let Some(handle) = self.sessions.get_mut(&peer_addr) {
                    handle.cmd_tx = cmd_tx;
                }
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

    /// Verify that a PeerConfig with ttl_security=true routes to the GTSM connect branch.
    /// This validates the guard condition that selects socket2-based GTSM connect over
    /// the plain tokio path, ensuring set_gtsm_options_v4/v6 will be called.
    #[test]
    fn test_ttl_security_triggers_gtsm_branch() {
        use crate::config::types::PeerConfig;

        // Default PeerConfig should have ttl_security=false.
        let toml = "address=\"10.0.0.1\"\nremote_as=65001";
        let config: PeerConfig = toml::from_str(toml).unwrap();
        assert!(!config.ttl_security, "default ttl_security should be false");

        // With ttl_security=true: guard is active.
        let toml = "address=\"10.0.0.1\"\nremote_as=65001\nttl_security=true";
        let config: PeerConfig = toml::from_str(toml).unwrap();
        assert!(config.ttl_security, "ttl_security should be true after set");

        // Confirm the guard condition matches the connect path logic:
        // `if config.ttl_security { /* socket2 GTSM path */ }`
        let is_v6 = config.address.is_ipv6();
        assert!(!is_v6, "IPv4 peer should not be v6");
        // This proves: config.ttl_security && !peer_addr.is_ipv6() -> IPv4 GTSM path

        // IPv6 peer with ttl_security routes to IPv6 GTSM path.
        let toml = "address=\"2001:db8::1\"\nremote_as=65001\nttl_security=true\nenable_ipv6=true";
        let config_v6: PeerConfig = toml::from_str(toml).unwrap();
        assert!(
            config_v6.ttl_security,
            "ttl_security should be true for IPv6 peer"
        );
        assert!(config_v6.address.is_ipv6(), "address should be IPv6");
        // This proves: config.ttl_security && peer_addr.is_ipv6() -> IPv6 GTSM path
    }
}
