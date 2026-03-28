use futures::{SinkExt, StreamExt};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_util::codec::Framed;

use crate::bgp::attributes::UpdateParseError;
use crate::bgp::capabilities::Capability;
use crate::bgp::codec::BgpCodec;
use crate::bgp::fsm::{Action, Event, Fsm, State};
use crate::bgp::messages::{BgpMessage, NotificationMessage, OpenMessage};
use crate::bgp::update::{parse_update, parse_update_add_path, ParsedUpdate};
use crate::config::types::{PeerConfig, RouterConfig};
use crate::rib::manager::RibCommand;
use crate::rib::types::{PeerInfo, RouteSource};

// ============================================================================
// Channel message types
// ============================================================================

#[derive(Debug)]
#[allow(dead_code)]
pub(crate) enum PeerCommand {
    Shutdown,
    /// RFC 9003: Send Cease NOTIFICATION with shutdown reason, then tear down.
    ShutdownWithReason(String),
    /// BFD session went down — send NOTIFICATION Cease subcode 10 (BFD Down) and tear down.
    BfdShutdown,
    /// Send a BGP message (UPDATE or other) to the peer.
    SendUpdate(BgpMessage),
}

#[derive(Debug)]
pub(crate) enum PeerEvent {
    SessionEstablished {
        peer_addr: SocketAddr,
        negotiated_hold_time: Duration,
        peer_open: OpenMessage,
        cmd_tx: tokio::sync::mpsc::Sender<PeerCommand>, // real sender for this session
    },
    SessionDown {
        peer_addr: SocketAddr,
        reason: crate::bgp::fsm::SessionDownReason,
        /// RFC 9003: shutdown reason from received Cease NOTIFICATION, if any.
        shutdown_reason: Option<String>,
    },
    /// Carries the parsed UPDATE (announcements and/or withdrawals).
    UpdateReceived {
        peer_addr: SocketAddr,
        update: ParsedUpdate,
    },
    /// Sent by the outgoing retry loop each time it creates a fresh (cmd_tx, cmd_rx) pair
    /// before starting a new session attempt. PeerManager uses this to keep the sessions
    /// map's cmd_tx current so Shutdown commands reach the active session.
    SessionCmdTxUpdated {
        peer_addr: std::net::IpAddr,
        cmd_tx: tokio::sync::mpsc::Sender<PeerCommand>,
    },
}

// ============================================================================
// Helper: map incoming BGP message to FSM event
// (Note: BgpMessage::Update is handled separately before calling this)
// ============================================================================

fn msg_to_event(msg: BgpMessage) -> Event {
    match msg {
        BgpMessage::Open(open) => Event::BgpOpen(open),
        BgpMessage::Keepalive => Event::KeepaliveMsg,
        BgpMessage::Update(_payload) => Event::UpdateMsg, // fallback — normally handled before this
        BgpMessage::Notification(notif) => Event::NotifyMsg(notif),
        BgpMessage::RouteRefresh(_) => Event::UpdateMsg, // pre-dispatched to RIB; fallback safety
    }
}

// ============================================================================
// Action executor
// ============================================================================

/// Execute a Vec<Action> produced by the FSM.
///
/// Returns Err(()) if the session should terminate (CloseTcpConnection received).
#[allow(clippy::too_many_arguments)]
async fn execute_actions(
    actions: Vec<Action>,
    framed: &mut Framed<TcpStream, BgpCodec>,
    hold_timer: &mut Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    keepalive_timer: &mut Option<tokio::time::Interval>,
    send_hold_timer: &mut Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    connect_retry_timer: &mut Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    peer_tx: &tokio::sync::mpsc::Sender<PeerEvent>,
    cmd_tx: &tokio::sync::mpsc::Sender<PeerCommand>,
    peer_addr: &IpAddr,
    negotiated_hold_time: Duration,
    session_state: &mut SessionState,
    connect_retry_interval: Duration,
) -> Result<(), ()> {
    let mut should_close = false;
    // Tracks whether a previous SendMessage call failed. Once the TCP stream
    // is broken we skip further sends but continue processing non-send actions
    // (CancelTimers, CloseTcpConnection, ReportSessionDown) so teardown
    // always completes and PeerManager is notified.
    let mut send_broken = false;

    for action in actions {
        match action {
            Action::SendMessage(msg) => {
                // CRITICAL: SendMessage always precedes CloseTcpConnection in the FSM
                // action vec, so NOTIFICATION is sent before TCP close.
                if send_broken {
                    // Socket already broken — skip the send but keep processing.
                    continue;
                }
                if let Err(e) = framed.send(msg).await {
                    tracing::warn!(peer = %peer_addr, error = %e, "BGP send failed — TCP connection broken");
                    send_broken = true;
                    should_close = true;
                    // Continue processing remaining actions so CloseTcpConnection
                    // and ReportSessionDown still execute.
                    continue;
                }
                // After sending any message, reset send_hold_timer if active
                if let Some(ref mut t) = send_hold_timer {
                    t.as_mut()
                        .reset(tokio::time::Instant::now() + Duration::from_secs(8 * 60));
                }
            }
            Action::StartHoldTimer(dur) => {
                *hold_timer = Some(Box::pin(tokio::time::sleep(dur)));
            }
            Action::ResetHoldTimer => {
                if !negotiated_hold_time.is_zero() {
                    *hold_timer = Some(Box::pin(tokio::time::sleep(negotiated_hold_time)));
                }
            }
            Action::CancelHoldTimer => {
                *hold_timer = None;
            }
            Action::StartKeepaliveTimer(dur) => {
                *keepalive_timer = Some(tokio::time::interval(dur));
            }
            Action::ResetKeepaliveTimer => {
                // Interval ticks on its own schedule; no explicit reset needed.
            }
            Action::CancelKeepaliveTimer => {
                *keepalive_timer = None;
            }
            Action::StartSendHoldTimer(dur) => {
                *send_hold_timer = Some(Box::pin(tokio::time::sleep(dur)));
            }
            Action::ResetSendHoldTimer => {
                if let Some(ref mut t) = send_hold_timer {
                    t.as_mut()
                        .reset(tokio::time::Instant::now() + Duration::from_secs(8 * 60));
                }
            }
            Action::CancelTimers => {
                *hold_timer = None;
                *keepalive_timer = None;
                *send_hold_timer = None;
                *connect_retry_timer = None;
            }
            Action::CloseTcpConnection => {
                // Deferred to end of batch — ensures SendMessage(Notification) runs first.
                should_close = true;
            }
            Action::StartConnectRetryTimer => {
                *connect_retry_timer = Some(Box::pin(tokio::time::sleep(connect_retry_interval)));
            }
            Action::CancelConnectRetryTimer => {
                *connect_retry_timer = None;
            }
            Action::InitiateTcpConnect(_addr) => {
                // Reconnect is handled by PeerManager's retry loop; ignored here.
            }
            Action::ReportSessionEstablished {
                negotiated_hold_time: hold,
                peer_open,
            } => {
                // Record session state for UPDATE processing
                let remote_as = peer_open.my_as as u32;
                let local_as = session_state.local_as;
                session_state.peer_is_ibgp = remote_as == local_as;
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
                let peer_supports_ipv6_unicast = peer_open
                    .capabilities
                    .iter()
                    .any(|c| matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 }));
                // RFC 9234: extract BGP Role the peer advertised in OPEN
                let peer_bgp_role = peer_open.capabilities.iter().find_map(|c| match c {
                    Capability::BgpRole(r) => Some(*r),
                    _ => None,
                });
                // RFC 7911 Add-Path negotiation
                let (
                    peer_add_path_send_ipv4,
                    peer_add_path_recv_ipv4,
                    peer_add_path_send_ipv6,
                    peer_add_path_recv_ipv6,
                ) = {
                    let mut send_v4 = false;
                    let mut recv_v4 = false;
                    let mut send_v6 = false;
                    let mut recv_v6 = false;
                    // Find peer's AddPath capability entries
                    for cap in &peer_open.capabilities {
                        if let Capability::AddPath { entries } = cap {
                            for &(afi, safi, dir) in entries {
                                let peer_can_send = dir == 2 || dir == 3;
                                let peer_can_recv = dir == 1 || dir == 3;
                                if afi == 1 && safi == 1 {
                                    // Negotiated send: local is configured to send AND peer can receive
                                    // Negotiated recv: local is configured to receive AND peer can send
                                    // We derive local config from the FSM's add_path fields via the open
                                    // The local config is tracked via session_state (set from config in main)
                                    // For now we derive: if peer advertises Add-Path for this AFI, negotiate
                                    // Conservative: only activate if peer explicitly signals the direction
                                    send_v4 = peer_can_recv; // peer can receive our sends
                                    recv_v4 = peer_can_send; // peer can send to us
                                } else if afi == 2 && safi == 1 {
                                    send_v6 = peer_can_recv;
                                    recv_v6 = peer_can_send;
                                }
                            }
                        }
                    }
                    (send_v4, recv_v4, send_v6, recv_v6)
                };
                // RFC 8538: record whether the established peer supports GR, for
                // NOTIFICATION classification on session down.
                session_state.peer_supports_gr = peer_supports_gr;
                session_state.peer_supports_ipv6_unicast = peer_supports_ipv6_unicast;
                session_state.peer_add_path_recv_ipv4 = peer_add_path_recv_ipv4;
                session_state.peer_add_path_recv_ipv6 = peer_add_path_recv_ipv6;
                session_state.peer_info = Some(PeerInfo {
                    peer_addr: SocketAddr::new(*peer_addr, 179),
                    bgp_id: peer_open.bgp_id,
                    remote_as,
                    peer_is_4byte,
                    peer_supports_route_refresh,
                    peer_supports_gr,
                    peer_supports_enhanced_route_refresh,
                    peer_supports_ipv6_unicast,
                    peer_bgp_role,
                    peer_add_path_send_ipv4,
                    peer_add_path_recv_ipv4,
                    peer_add_path_send_ipv6,
                    peer_add_path_recv_ipv6,
                });
                session_state.remote_as = remote_as;

                let sock_addr = SocketAddr::new(*peer_addr, 179);
                peer_tx
                    .send(PeerEvent::SessionEstablished {
                        peer_addr: sock_addr,
                        negotiated_hold_time: hold,
                        peer_open,
                        cmd_tx: cmd_tx.clone(),
                    })
                    .await
                    .ok();
            }
            Action::ReportSessionDown(reason) => {
                // RFC 8538: enrich NotificationReceived to NotificationReceivedGraceful
                // when the established peer supports GR and the notification is NOT a Hard Reset.
                let effective_reason = if matches!(
                    reason,
                    crate::bgp::fsm::SessionDownReason::NotificationReceived
                ) {
                    if let Some(ref notif) = session_state.last_notification {
                        if !notif.is_hard_reset() && session_state.peer_supports_gr {
                            crate::bgp::fsm::SessionDownReason::NotificationReceivedGraceful
                        } else {
                            reason
                        }
                    } else {
                        reason
                    }
                } else {
                    reason
                };
                let sock_addr = SocketAddr::new(*peer_addr, 179);
                peer_tx
                    .send(PeerEvent::SessionDown {
                        peer_addr: sock_addr,
                        reason: effective_reason,
                        shutdown_reason: session_state.last_shutdown_reason.clone(),
                    })
                    .await
                    .ok();
            }
        }
    }

    if should_close {
        use tokio::io::AsyncWriteExt;
        framed.get_mut().shutdown().await.ok();
        return Err(());
    }

    Ok(())
}

// ============================================================================
// Session state tracked across the FSM loop
// ============================================================================

struct SessionState {
    local_as: u32,
    peer_is_ibgp: bool,
    peer_info: Option<PeerInfo>,
    remote_as: u32,
    /// Last NOTIFICATION received from the peer (used for GR NOTIFICATION classification).
    last_notification: Option<NotificationMessage>,
    /// RFC 9003: last received shutdown reason from Cease NOTIFICATION.
    pub last_shutdown_reason: Option<String>,
    /// True once we receive ReportSessionEstablished with GR capability in peer OPEN.
    peer_supports_gr: bool,
    /// True once peer OPEN contains MultiprotocolExtensions { afi: 2, safi: 1 }.
    peer_supports_ipv6_unicast: bool,
    /// RFC 7911: negotiated — we receive Add-Path NLRI from this peer (IPv4 unicast).
    /// When true, inbound UPDATEs are decoded with parse_update_add_path().
    peer_add_path_recv_ipv4: bool,
    /// RFC 7911: negotiated — we receive Add-Path NLRI from this peer (IPv6 unicast).
    peer_add_path_recv_ipv6: bool,
}

impl SessionState {
    fn new(local_as: u32) -> Self {
        Self {
            local_as,
            peer_is_ibgp: false,
            peer_info: None,
            remote_as: 0,
            last_notification: None,
            last_shutdown_reason: None,
            peer_supports_gr: false,
            peer_supports_ipv6_unicast: false,
            peer_add_path_recv_ipv4: false,
            peer_add_path_recv_ipv6: false,
        }
    }

    fn route_source(&self) -> RouteSource {
        if self.peer_is_ibgp {
            let peer_addr = self
                .peer_info
                .as_ref()
                .map(|pi| match pi.peer_addr.ip() {
                    std::net::IpAddr::V4(ip) => ip,
                    _ => std::net::Ipv4Addr::UNSPECIFIED,
                })
                .unwrap_or(std::net::Ipv4Addr::UNSPECIFIED);
            RouteSource::Ibgp {
                remote_as: self.remote_as,
                peer_addr,
            }
        } else {
            RouteSource::Ebgp {
                remote_as: self.remote_as,
            }
        }
    }
}

// ============================================================================
// Peer session task — Framed select! loop driving FSM
// ============================================================================

/// Drives a single BGP peer session from TCP connection to teardown.
///
/// All TCP I/O goes through `Framed<TcpStream, BgpCodec>` — no direct
/// TcpStream::read calls are made, making the select! loop cancel-safe because
/// Framed owns its internal BytesMut buffer.
///
/// `rib_tx` is the RibManager channel; pass `None` in tests that don't need RIB.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn peer_session_task(
    config: PeerConfig,
    router_config: RouterConfig,
    stream: TcpStream,
    is_outgoing: bool,
    peer_tx: tokio::sync::mpsc::Sender<PeerEvent>,
    cmd_tx: tokio::sync::mpsc::Sender<PeerCommand>,
    mut cmd_rx: tokio::sync::mpsc::Receiver<PeerCommand>,
    rib_tx: Option<tokio::sync::mpsc::Sender<RibCommand>>,
) {
    let peer_socket = SocketAddr::new(config.address, 179);
    let mut framed = Framed::new(stream, BgpCodec);
    let mut fsm = Fsm::new(
        router_config.local_as,
        router_config.router_id,
        Duration::from_secs(router_config.hold_time),
        peer_socket,
        router_config.is_restarting,
        config.enable_ipv6,
        config.bgp_role,
        config.strict_mode,
        config.add_path_send,
        config.add_path_receive,
    );

    let connect_retry_interval = Duration::from_secs(config.connect_retry_interval);

    let mut session_state = SessionState::new(router_config.local_as);

    // Timer slots — None means "not running"
    let mut connect_retry_timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>> = None;
    let mut hold_timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>> = None;
    let mut keepalive_timer: Option<tokio::time::Interval> = None;
    let mut send_hold_timer: Option<std::pin::Pin<Box<tokio::time::Sleep>>> = None;

    // Fire the initial FSM events.
    // The FSM starts in Idle. We need AutomaticStart (Idle→Connect) first,
    // then TcpConnectionEstablished (Connect→OpenSent, which sends OPEN).
    // This applies to both outgoing (PeerManager already connected TCP)
    // and incoming (PeerManager accepted TCP) connections.
    let start_actions = fsm.handle(Event::AutomaticStart);
    let tcp_actions = fsm.handle(Event::TcpConnectionEstablished { is_outgoing });
    let mut initial_actions = start_actions;
    initial_actions.extend(tcp_actions);

    let negotiated = fsm.negotiated_hold_time;
    if execute_actions(
        initial_actions,
        &mut framed,
        &mut hold_timer,
        &mut keepalive_timer,
        &mut send_hold_timer,
        &mut connect_retry_timer,
        &peer_tx,
        &cmd_tx,
        &config.address,
        negotiated,
        &mut session_state,
        connect_retry_interval,
    )
    .await
    .is_err()
    {
        return;
    }

    // -------------------------------------------------------------------------
    // Main select! loop
    // -------------------------------------------------------------------------
    loop {
        let neg_hold = fsm.negotiated_hold_time;

        tokio::select! {
            // -----------------------------------------------------------------
            // Incoming BGP messages — cancel-safe (Framed owns its BytesMut buffer)
            // -----------------------------------------------------------------
            result = framed.next() => {
                match result {
                    Some(Ok(msg)) => {
                        // Special handling for ROUTE-REFRESH — dispatch to RIB manager without FSM involvement
                        if let BgpMessage::RouteRefresh(_) = msg {
                            if let Some(ref rib_tx) = rib_tx {
                                let peer_addr_socket = SocketAddr::new(config.address, 179);
                                if rib_tx.try_send(RibCommand::RouteRefreshReceived {
                                    peer: peer_addr_socket,
                                }).is_err() {
                                    tracing::debug!(peer = %config.address, "RouteRefresh: RIB channel full or closed — ignoring");
                                }
                            } else {
                                tracing::debug!(peer = %config.address, "RouteRefresh: no RIB channel — ignoring");
                            }
                            continue;
                        }
                        // Special handling for UPDATE — parse and route to RIB manager
                        if let BgpMessage::Update(ref payload) = msg {
                            let payload = payload.clone();
                            // RFC 7911: use Add-Path parser when inbound receive is negotiated
                            let parse_result = if session_state.peer_add_path_recv_ipv4 {
                                parse_update_add_path(&payload, session_state.peer_is_ibgp)
                            } else {
                                parse_update(&payload, session_state.peer_is_ibgp)
                            };
                            match parse_result {
                                Ok(parsed) => {
                                    // RFC 4724 §2: detect End-of-RIB marker.
                                    // IPv4 EoR: completely empty UPDATE (no withdrawn, no attributes, no NLRI).
                                    let is_ipv4_eor = parsed.withdrawn.is_empty()
                                        && parsed.attributes.is_empty()
                                        && parsed.nlri.is_empty();

                                    // IPv6 EoR: UPDATE with only MP_UNREACH_NLRI { afi=2, safi=1, withdrawn=[] }
                                    // and no other NLRI (RFC 4724 §2 + RFC 4760).
                                    let ipv6_eor_attr = parsed.withdrawn.is_empty()
                                        && parsed.nlri.is_empty()
                                        && parsed.attributes.len() == 1
                                        && parsed.attributes.iter().any(|a| matches!(
                                            a,
                                            crate::bgp::attributes::PathAttribute::MpUnreachNlri { afi, safi, withdrawn }
                                            if *afi == 2 && *safi == 1 && withdrawn.is_empty()
                                        ));

                                    let is_eor = is_ipv4_eor || ipv6_eor_attr;

                                    // Send to RIB manager if channel available
                                    if let Some(ref rib_tx) = rib_tx {
                                        if let Some(ref peer_info) = session_state.peer_info {
                                            if is_ipv4_eor {
                                                let _ = rib_tx.try_send(RibCommand::EorReceived {
                                                    peer: peer_info.peer_addr,
                                                    afi: 1,
                                                    safi: 1,
                                                });
                                            } else if ipv6_eor_attr {
                                                let _ = rib_tx.try_send(RibCommand::EorReceived {
                                                    peer: peer_info.peer_addr,
                                                    afi: 2,
                                                    safi: 1,
                                                });
                                            } else {
                                                let _ = rib_tx.try_send(RibCommand::UpdateReceived {
                                                    peer: peer_info.peer_addr,
                                                    update: parsed.clone(),
                                                    peer_info: peer_info.clone(),
                                                    route_source: session_state.route_source(),
                                                });
                                            }
                                        }
                                    }
                                    // Send UpdateReceived PeerEvent for observers (non-EoR only)
                                    if !is_eor {
                                        let sock_addr = SocketAddr::new(config.address, 179);
                                        let _ = peer_tx.try_send(PeerEvent::UpdateReceived {
                                            peer_addr: sock_addr,
                                            update: parsed,
                                        });
                                    }
                                    // ALWAYS fire FSM UpdateMsg event — EoR is a valid UPDATE
                                    // and MUST reset the hold timer (RFC 4724 §2)
                                    let actions = fsm.handle(Event::UpdateMsg);
                                    let neg = fsm.negotiated_hold_time;
                                    if execute_actions(actions, &mut framed, &mut hold_timer,
                                        &mut keepalive_timer, &mut send_hold_timer,
                                        &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg,
                                        &mut session_state, connect_retry_interval)
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                                Err(UpdateParseError::SessionReset(notif)) => {
                                    // Malformed UPDATE requiring session reset — send NOTIFICATION
                                    let actions = fsm.handle(Event::UpdateMsgError(notif));
                                    execute_actions(actions, &mut framed, &mut hold_timer,
                                        &mut keepalive_timer, &mut send_hold_timer,
                                        &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg_hold,
                                        &mut session_state, connect_retry_interval)
                                        .await
                                        .ok();
                                    break;
                                }
                                Err(UpdateParseError::TreatAsWithdraw) => {
                                    // Drop the NLRI but keep session — still fire UpdateMsg for hold timer reset
                                    let actions = fsm.handle(Event::UpdateMsg);
                                    let neg = fsm.negotiated_hold_time;
                                    if execute_actions(actions, &mut framed, &mut hold_timer,
                                        &mut keepalive_timer, &mut send_hold_timer,
                                        &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg,
                                        &mut session_state, connect_retry_interval)
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                                Err(UpdateParseError::AttributeDiscard) => {
                                    // Drop the attribute, keep route and session
                                    let actions = fsm.handle(Event::UpdateMsg);
                                    let neg = fsm.negotiated_hold_time;
                                    if execute_actions(actions, &mut framed, &mut hold_timer,
                                        &mut keepalive_timer, &mut send_hold_timer,
                                        &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg,
                                        &mut session_state, connect_retry_interval)
                                        .await
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                            }
                        } else {
                            // RFC 8538: capture NOTIFICATION before FSM dispatch so
                            // ReportSessionDown enrichment can inspect it.
                            if let BgpMessage::Notification(ref notif) = msg {
                                session_state.last_notification = Some(notif.clone());
                                session_state.last_shutdown_reason = notif.shutdown_reason();
                                if let Some(ref reason) = session_state.last_shutdown_reason {
                                    tracing::info!(peer = %config.address, %reason, "received Cease NOTIFICATION with shutdown reason (RFC 9003)");
                                }
                            }
                            let event = msg_to_event(msg);
                            let actions = fsm.handle(event);
                            let neg = fsm.negotiated_hold_time;
                            if execute_actions(actions, &mut framed, &mut hold_timer,
                                &mut keepalive_timer, &mut send_hold_timer,
                                &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg,
                                &mut session_state, connect_retry_interval)
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                    Some(Err(_e)) => {
                        let notif = NotificationMessage { error_code: 1, error_subcode: 0, data: vec![] };
                        let actions = fsm.handle(Event::BgpHeaderError(notif));
                        execute_actions(actions, &mut framed, &mut hold_timer,
                            &mut keepalive_timer, &mut send_hold_timer,
                            &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg_hold,
                            &mut session_state, connect_retry_interval)
                            .await
                            .ok();
                        break;
                    }
                    None => break, // TCP EOF
                }
            }

            // -----------------------------------------------------------------
            // Hold timer expiry
            // -----------------------------------------------------------------
            _ = async {
                if let Some(ref mut t) = hold_timer { t.as_mut().await }
                else { std::future::pending().await }
            } => {
                hold_timer = None;
                let actions = fsm.handle(Event::HoldTimerExpired);
                execute_actions(actions, &mut framed, &mut hold_timer,
                    &mut keepalive_timer, &mut send_hold_timer,
                    &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg_hold,
                    &mut session_state, connect_retry_interval)
                    .await
                    .ok();
                if matches!(fsm.state, State::Idle) { break; }
            }

            // -----------------------------------------------------------------
            // Keepalive timer tick
            // -----------------------------------------------------------------
            _ = async {
                match keepalive_timer.as_mut() {
                    Some(t) => { t.tick().await; }
                    None => { std::future::pending::<()>().await; }
                }
            } => {
                let actions = fsm.handle(Event::KeepaliveTimerExpired);
                execute_actions(actions, &mut framed, &mut hold_timer,
                    &mut keepalive_timer, &mut send_hold_timer,
                    &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg_hold,
                    &mut session_state, connect_retry_interval)
                    .await
                    .ok();
            }

            // -----------------------------------------------------------------
            // SendHoldTimer expiry (RFC 9687)
            // -----------------------------------------------------------------
            _ = async {
                if let Some(ref mut t) = send_hold_timer { t.as_mut().await }
                else { std::future::pending().await }
            } => {
                send_hold_timer = None;
                let actions = fsm.handle(Event::SendHoldTimerExpired);
                execute_actions(actions, &mut framed, &mut hold_timer,
                    &mut keepalive_timer, &mut send_hold_timer,
                    &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg_hold,
                    &mut session_state, connect_retry_interval)
                    .await
                    .ok();
                break;
            }

            // -----------------------------------------------------------------
            // ConnectRetry timer
            // -----------------------------------------------------------------
            _ = async {
                if let Some(ref mut t) = connect_retry_timer { t.as_mut().await }
                else { std::future::pending().await }
            } => {
                connect_retry_timer = None;
                let actions = fsm.handle(Event::ConnectRetryTimerExpired);
                execute_actions(actions, &mut framed, &mut hold_timer,
                    &mut keepalive_timer, &mut send_hold_timer,
                    &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg_hold,
                    &mut session_state, connect_retry_interval)
                    .await
                    .ok();
            }

            // -----------------------------------------------------------------
            // Admin commands
            // -----------------------------------------------------------------
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(PeerCommand::Shutdown) | None => {
                        let actions = fsm.handle(Event::ManualStop);
                        execute_actions(actions, &mut framed, &mut hold_timer,
                            &mut keepalive_timer, &mut send_hold_timer,
                            &mut connect_retry_timer, &peer_tx, &cmd_tx, &config.address, neg_hold,
                            &mut session_state, connect_retry_interval)
                            .await
                            .ok();
                        break;
                    }
                    Some(PeerCommand::ShutdownWithReason(reason)) => {
                        let notif = NotificationMessage::administrative_shutdown_with_reason(&reason);
                        tracing::info!(peer = %config.address, %reason, "sending Cease NOTIFICATION with shutdown reason (RFC 9003)");
                        let _ = framed.send(BgpMessage::Notification(notif)).await;
                        use tokio::io::AsyncWriteExt;
                        framed.get_mut().shutdown().await.ok();
                        let sock_addr = std::net::SocketAddr::new(config.address, 179);
                        peer_tx.send(PeerEvent::SessionDown {
                            peer_addr: sock_addr,
                            reason: crate::bgp::fsm::SessionDownReason::ManualStop,
                            shutdown_reason: None,
                        }).await.ok();
                        break;
                    }
                    Some(PeerCommand::BfdShutdown) => {
                        // RFC 5880 + RFC 4271: BFD session down — send NOTIFICATION Cease
                        // error_code=6, subcode=10 (BFD Down), then tear down session.
                        tracing::warn!(peer = %config.address, "BFD session down — sending NOTIFICATION Cease BFD Down (subcode 10)");
                        let notif = NotificationMessage::bfd_down();
                        let _ = framed.send(BgpMessage::Notification(notif)).await;
                        use tokio::io::AsyncWriteExt;
                        framed.get_mut().shutdown().await.ok();
                        let sock_addr = std::net::SocketAddr::new(config.address, 179);
                        peer_tx.send(PeerEvent::SessionDown {
                            peer_addr: sock_addr,
                            reason: crate::bgp::fsm::SessionDownReason::ManualStop,
                            shutdown_reason: None,
                        }).await.ok();
                        break;
                    }
                    Some(PeerCommand::SendUpdate(msg)) => {
                        framed.send(msg).await.ok();
                    }
                }
            }
        }
    }
}
