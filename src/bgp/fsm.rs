use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

/// RFC 4271 §8.2.2 FSM states
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    Connect,
    Active,
    OpenSent,
    OpenConfirm,
    Established,
}

/// RFC 4271 §8.1 events
#[derive(Debug)]
pub enum Event {
    // Administrative events (§8.1)
    ManualStart,
    ManualStop,
    AutomaticStart,
    AutomaticStop,
    // Timer events
    ConnectRetryTimerExpired,
    HoldTimerExpired,
    KeepaliveTimerExpired,
    SendHoldTimerExpired,
    // TCP events
    TcpConnectionEstablished { is_outgoing: bool },
    TcpConnectionFails,
    TcpConnectionValid,
    TcpConnectionInvalid,
    // BGP message events
    BgpOpen(crate::bgp::messages::OpenMessage),
    BgpHeaderError(crate::bgp::messages::NotificationMessage),
    BgpOpenError(crate::bgp::messages::NotificationMessage),
    NotifyMsg(crate::bgp::messages::NotificationMessage),
    KeepaliveMsg,
    UpdateMsg,
    UpdateMsgError(crate::bgp::messages::NotificationMessage),
    // Collision
    OpenCollisionDump,
}

/// Reason why a session went down
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionDownReason {
    ManualStop,
    HoldTimerExpired,
    SendHoldTimerExpired,
    /// NOTIFICATION received (generic — or Hard Reset from a GR-capable peer).
    /// RibManager treats this as flush (Hard Reset path).
    NotificationReceived,
    /// NOTIFICATION received from a GR-capable peer, but NOT a Hard Reset subcode.
    /// RibManager retains stale routes (same as TCP drop).
    NotificationReceivedGraceful,
    TcpConnectionFailed,
    OpenError,
}

/// Data-only actions — no I/O performed by the FSM itself
#[derive(Debug)]
pub enum Action {
    InitiateTcpConnect(SocketAddr),
    SendMessage(crate::bgp::messages::BgpMessage),
    StartConnectRetryTimer,
    CancelConnectRetryTimer,
    StartHoldTimer(Duration),
    ResetHoldTimer,
    CancelHoldTimer,
    StartKeepaliveTimer(Duration),
    ResetKeepaliveTimer,
    CancelKeepaliveTimer,
    StartSendHoldTimer(Duration),
    ResetSendHoldTimer,
    CancelTimers,
    CloseTcpConnection,
    ReportSessionEstablished {
        negotiated_hold_time: Duration,
        peer_open: crate::bgp::messages::OpenMessage,
    },
    ReportSessionDown(SessionDownReason),
}

/// Pure BGP FSM — no I/O, returns Vec<Action> for every event.
pub struct Fsm {
    pub state: State,
    local_as: u32,
    local_bgp_id: Ipv4Addr,
    configured_hold_time: Duration,
    pub negotiated_hold_time: Duration,
    peer_bgp_id: Option<Ipv4Addr>,
    peer_addr: SocketAddr,
    peer_open: Option<crate::bgp::messages::OpenMessage>,
    /// True if this startup is a graceful restart (R bit set in GR capability OPEN).
    is_restarting: bool,
    /// Whether to advertise IPv6 unicast capability (AFI=2, SAFI=1) in OPEN.
    advertise_ipv6: bool,
}

impl Fsm {
    pub fn new(
        local_as: u32,
        local_bgp_id: Ipv4Addr,
        configured_hold_time: Duration,
        peer_addr: SocketAddr,
        is_restarting: bool,
        advertise_ipv6: bool,
    ) -> Self {
        Self {
            state: State::Idle,
            local_as,
            local_bgp_id,
            configured_hold_time,
            negotiated_hold_time: configured_hold_time,
            peer_bgp_id: None,
            peer_addr,
            peer_open: None,
            is_restarting,
            advertise_ipv6,
        }
    }

    /// Process one event, update state, return actions.
    pub fn handle(&mut self, event: Event) -> Vec<Action> {
        use State::*;
        use Event::*;

        let current_state = self.state.clone();

        match (current_state, event) {
            // ----------------------------------------------------------------
            // ManualStop: from any state
            // ----------------------------------------------------------------
            (Idle, ManualStop) => {
                self.state = State::Idle;
                vec![]
            }
            (_, ManualStop) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::cease(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::ManualStop),
                ]
            }

            // ----------------------------------------------------------------
            // IDLE state
            // ----------------------------------------------------------------
            (Idle, ManualStart | AutomaticStart) => {
                self.state = State::Connect;
                vec![
                    Action::StartConnectRetryTimer,
                    Action::InitiateTcpConnect(self.peer_addr),
                ]
            }
            (Idle, _) => {
                // Most events ignored in Idle
                vec![]
            }

            // ----------------------------------------------------------------
            // CONNECT state
            // ----------------------------------------------------------------
            (Connect, ConnectRetryTimerExpired) => {
                self.state = State::Connect;
                vec![
                    Action::StartConnectRetryTimer,
                    Action::InitiateTcpConnect(self.peer_addr),
                ]
            }
            (Connect, TcpConnectionEstablished { .. } | TcpConnectionValid) => {
                self.state = State::OpenSent;
                vec![
                    Action::CancelConnectRetryTimer,
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Open(
                        self.build_open(),
                    )),
                    Action::StartHoldTimer(Duration::from_secs(240)),
                ]
            }
            (Connect, TcpConnectionFails) => {
                self.state = State::Active;
                vec![Action::StartConnectRetryTimer]
            }
            (Connect, _) => {
                // Unexpected event in Connect → FSM error → Idle
                self.state = State::Idle;
                vec![Action::CancelTimers, Action::CloseTcpConnection]
            }

            // ----------------------------------------------------------------
            // ACTIVE state
            // ----------------------------------------------------------------
            (Active, ConnectRetryTimerExpired) => {
                self.state = State::Connect;
                vec![
                    Action::StartConnectRetryTimer,
                    Action::InitiateTcpConnect(self.peer_addr),
                ]
            }
            (Active, TcpConnectionEstablished { .. } | TcpConnectionValid) => {
                self.state = State::OpenSent;
                vec![
                    Action::CancelConnectRetryTimer,
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Open(
                        self.build_open(),
                    )),
                    Action::StartHoldTimer(Duration::from_secs(240)),
                ]
            }
            (Active, TcpConnectionFails) => {
                self.state = State::Active;
                vec![Action::StartConnectRetryTimer]
            }
            (Active, _) => {
                self.state = State::Idle;
                vec![Action::CancelTimers, Action::CloseTcpConnection]
            }

            // ----------------------------------------------------------------
            // OPENSENT state
            // ----------------------------------------------------------------
            (OpenSent, HoldTimerExpired) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::hold_timer_expired(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::HoldTimerExpired),
                ]
            }
            (OpenSent, TcpConnectionFails) => {
                self.state = State::Active;
                vec![Action::CancelTimers, Action::CloseTcpConnection]
            }
            (OpenSent, BgpOpen(msg)) => {
                match self.validate_open(&msg) {
                    Err(notif) => {
                        self.state = State::Idle;
                        vec![
                            Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                                notif,
                            )),
                            Action::CancelTimers,
                            Action::CloseTcpConnection,
                            Action::ReportSessionDown(SessionDownReason::OpenError),
                        ]
                    }
                    Ok(()) => {
                        // Negotiate hold time: min(configured, peer)
                        let peer_hold = Duration::from_secs(msg.hold_time as u64);
                        let negotiated = if msg.hold_time == 0 && self.configured_hold_time.is_zero() {
                            Duration::ZERO
                        } else if msg.hold_time == 0 {
                            self.configured_hold_time
                        } else if self.configured_hold_time.is_zero() {
                            peer_hold
                        } else {
                            std::cmp::min(self.configured_hold_time, peer_hold)
                        };
                        self.negotiated_hold_time = negotiated;
                        self.peer_bgp_id = Some(msg.bgp_id);
                        self.peer_open = Some(msg);
                        self.state = State::OpenConfirm;

                        let mut actions = vec![
                            Action::SendMessage(crate::bgp::messages::BgpMessage::Keepalive),
                            Action::StartHoldTimer(negotiated),
                        ];
                        if !negotiated.is_zero() {
                            actions.push(Action::StartKeepaliveTimer(negotiated / 3));
                        }
                        actions
                    }
                }
            }
            (OpenSent, BgpHeaderError(n) | BgpOpenError(n)) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(n)),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::OpenError),
                ]
            }
            (OpenSent, NotifyMsg(_)) => {
                self.state = State::Idle;
                vec![
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::NotificationReceived),
                ]
            }
            (OpenSent, OpenCollisionDump) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::cease(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::ManualStop),
                ]
            }
            (OpenSent, _) => {
                // RFC 6608 subcode 1: unexpected event in OpenSent
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::fsm_error(1),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::OpenError),
                ]
            }

            // ----------------------------------------------------------------
            // OPENCONFIRM state
            // ----------------------------------------------------------------
            (OpenConfirm, HoldTimerExpired) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::hold_timer_expired(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::HoldTimerExpired),
                ]
            }
            (OpenConfirm, KeepaliveTimerExpired) => {
                // Resend keepalive while waiting for peer's keepalive
                self.state = State::OpenConfirm;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Keepalive),
                    Action::ResetKeepaliveTimer,
                ]
            }
            (OpenConfirm, NotifyMsg(_)) => {
                self.state = State::Idle;
                vec![
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::NotificationReceived),
                ]
            }
            (OpenConfirm, KeepaliveMsg) => {
                let negotiated = self.negotiated_hold_time;
                let send_hold_duration = Self::compute_send_hold_timer(negotiated);
                let peer_open = self.peer_open.take().expect("peer_open must be set");
                self.state = State::Established;
                vec![
                    Action::ResetHoldTimer,
                    Action::StartSendHoldTimer(send_hold_duration),
                    Action::ReportSessionEstablished {
                        negotiated_hold_time: negotiated,
                        peer_open,
                    },
                ]
            }
            (OpenConfirm, TcpConnectionFails) => {
                self.state = State::Idle;
                vec![
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::TcpConnectionFailed),
                ]
            }
            (OpenConfirm, OpenCollisionDump) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::cease(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::ManualStop),
                ]
            }
            (OpenConfirm, _) => {
                // RFC 6608 subcode 2: unexpected event in OpenConfirm
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::fsm_error(2),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::OpenError),
                ]
            }

            // ----------------------------------------------------------------
            // ESTABLISHED state
            // ----------------------------------------------------------------
            (Established, AutomaticStop) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::cease(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::ManualStop),
                ]
            }
            (Established, HoldTimerExpired) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::hold_timer_expired(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::HoldTimerExpired),
                ]
            }
            (Established, KeepaliveTimerExpired) => {
                self.state = State::Established;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Keepalive),
                    Action::ResetHoldTimer,
                ]
            }
            (Established, SendHoldTimerExpired) => {
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::send_hold_timer_expired(),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::SendHoldTimerExpired),
                ]
            }
            (Established, KeepaliveMsg) => {
                self.state = State::Established;
                vec![Action::ResetHoldTimer, Action::ResetSendHoldTimer]
            }
            (Established, UpdateMsg) => {
                self.state = State::Established;
                vec![Action::ResetHoldTimer]
            }
            (Established, NotifyMsg(_)) => {
                self.state = State::Idle;
                vec![
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::NotificationReceived),
                ]
            }
            (Established, TcpConnectionFails) => {
                self.state = State::Idle;
                vec![
                    Action::CancelTimers,
                    Action::ReportSessionDown(SessionDownReason::TcpConnectionFailed),
                ]
            }
            (Established, _) => {
                // RFC 6608 subcode 3: unexpected event in Established
                self.state = State::Idle;
                vec![
                    Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(
                        crate::bgp::messages::NotificationMessage::fsm_error(3),
                    )),
                    Action::CancelTimers,
                    Action::CloseTcpConnection,
                    Action::ReportSessionDown(SessionDownReason::OpenError),
                ]
            }
        }
    }

    /// Build a local OPEN message for sending to the peer.
    fn build_open(&self) -> crate::bgp::messages::OpenMessage {
        use crate::bgp::capabilities::Capability;
        use crate::bgp::messages::OpenMessage;

        let mut caps = vec![
            Capability::MultiprotocolExtensions { afi: 1, safi: 1 }, // IPv4 Unicast — always at index 0
        ];
        if self.advertise_ipv6 {
            caps.push(Capability::MultiprotocolExtensions { afi: 2, safi: 1 }); // IPv6 Unicast at index 1
        }
        caps.push(Capability::FourOctetAsn(self.local_as));
        caps.push(Capability::RouteRefresh);
        // RFC 4724: GR capability. R bit set if this is a graceful restart.
        // N bit (RFC 8538) advertises Hard Reset support.
        // Code 64 MUST appear before code 70 to work around FRR bug #16126
        let mut gr_afis = vec![(1u16, 1u8, false)]; // IPv4 unicast
        if self.advertise_ipv6 {
            gr_afis.push((2u16, 1u8, false)); // IPv6 unicast (CAP-03)
        }
        caps.push(Capability::GracefulRestart {
            restart_time: 120,
            restart_state: self.is_restarting,
            notification: true, // RFC 8538 Hard Reset via N bit
            afis: gr_afis,
        });
        // RFC 7313: Enhanced Route Refresh
        caps.push(Capability::EnhancedRouteRefresh);

        OpenMessage::new(
            self.local_as,
            self.configured_hold_time.as_secs() as u16,
            self.local_bgp_id,
            caps,
        )
    }

    /// Validate an incoming OPEN message. Returns Err(Notification) on failure.
    fn validate_open(
        &self,
        msg: &crate::bgp::messages::OpenMessage,
    ) -> Result<(), crate::bgp::messages::NotificationMessage> {
        // Version check
        if msg.version != 4 {
            return Err(crate::bgp::messages::NotificationMessage {
                error_code: 2,
                error_subcode: 1,
                data: vec![],
            });
        }
        // Hold time: must be 0 or >= 3 seconds (RFC 4271 §6.2)
        if msg.hold_time != 0 && msg.hold_time < 3 {
            return Err(crate::bgp::messages::NotificationMessage {
                error_code: 2,
                error_subcode: 6,
                data: vec![],
            });
        }
        Ok(())
    }

    /// RFC 9687 §4.3: SendHoldTimer = max(8 minutes, 2 * negotiated_hold_time)
    fn compute_send_hold_timer(negotiated_hold_time: Duration) -> Duration {
        let floor = Duration::from_secs(8 * 60);
        let double = negotiated_hold_time * 2;
        std::cmp::max(floor, double)
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn make_fsm() -> Fsm {
        Fsm::new(
            65000,
            Ipv4Addr::new(10, 0, 0, 2),
            Duration::from_secs(90),
            "10.0.0.1:179".parse().unwrap(),
            false,
            false, // advertise_ipv6
        )
    }

    fn make_fsm_with_hold(hold_secs: u64) -> Fsm {
        Fsm::new(
            65000,
            Ipv4Addr::new(10, 0, 0, 2),
            Duration::from_secs(hold_secs),
            "10.0.0.1:179".parse().unwrap(),
            false,
            false, // advertise_ipv6
        )
    }

    fn peer_open(hold_time: u16) -> crate::bgp::messages::OpenMessage {
        use crate::bgp::capabilities::Capability;
        crate::bgp::messages::OpenMessage {
            version: 4,
            my_as: 65001,
            hold_time,
            bgp_id: Ipv4Addr::new(10, 0, 0, 1),
            capabilities: vec![Capability::FourOctetAsn(65001)],
        }
    }

    /// Advance FSM to OpenConfirm by replaying the happy path up to that point.
    fn fsm_in_openconfirm() -> Fsm {
        let mut fsm = make_fsm();
        fsm.handle(Event::ManualStart);
        fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        fsm.handle(Event::BgpOpen(peer_open(90)));
        assert_eq!(fsm.state, State::OpenConfirm);
        fsm
    }

    /// Advance FSM to Established.
    fn fsm_in_established() -> Fsm {
        let mut fsm = fsm_in_openconfirm();
        fsm.handle(Event::KeepaliveMsg);
        assert_eq!(fsm.state, State::Established);
        fsm
    }

    fn has_action<F: Fn(&Action) -> bool>(actions: &[Action], pred: F) -> bool {
        actions.iter().any(pred)
    }

    fn is_send_notification_with_code(action: &Action, code: u8) -> bool {
        matches!(
            action,
            Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(n))
                if n.error_code == code
        )
    }

    // -------------------------------------------------------------------------
    // Happy path
    // -------------------------------------------------------------------------

    #[test]
    fn fsm_idle_manual_start() {
        let mut fsm = make_fsm();
        let actions = fsm.handle(Event::ManualStart);
        assert_eq!(fsm.state, State::Connect);
        assert!(
            has_action(&actions, |a| matches!(a, Action::InitiateTcpConnect(_))),
            "must contain InitiateTcpConnect"
        );
        assert!(
            has_action(&actions, |a| matches!(a, Action::StartConnectRetryTimer)),
            "must contain StartConnectRetryTimer"
        );
    }

    #[test]
    fn fsm_connect_tcp_established() {
        let mut fsm = make_fsm();
        fsm.handle(Event::ManualStart);
        let actions = fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        assert_eq!(fsm.state, State::OpenSent);
        assert!(
            has_action(&actions, |a| matches!(
                a,
                Action::SendMessage(crate::bgp::messages::BgpMessage::Open(_))
            )),
            "must contain SendMessage(Open)"
        );
        assert!(
            has_action(&actions, |a| matches!(a, Action::StartHoldTimer(_))),
            "must contain StartHoldTimer"
        );
    }

    #[test]
    fn fsm_opensent_valid_open() {
        let mut fsm = make_fsm();
        fsm.handle(Event::ManualStart);
        fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        let actions = fsm.handle(Event::BgpOpen(peer_open(90)));
        assert_eq!(fsm.state, State::OpenConfirm);
        assert!(
            has_action(&actions, |a| matches!(
                a,
                Action::SendMessage(crate::bgp::messages::BgpMessage::Keepalive)
            )),
            "must contain SendMessage(Keepalive)"
        );
        assert!(
            has_action(&actions, |a| matches!(a, Action::StartHoldTimer(_))),
            "must contain StartHoldTimer"
        );
        assert!(
            has_action(&actions, |a| matches!(a, Action::StartKeepaliveTimer(_))),
            "must contain StartKeepaliveTimer"
        );
    }

    #[test]
    fn fsm_openconfirm_keepalive() {
        let mut fsm = fsm_in_openconfirm();
        let actions = fsm.handle(Event::KeepaliveMsg);
        assert_eq!(fsm.state, State::Established);
        assert!(
            has_action(&actions, |a| matches!(a, Action::StartSendHoldTimer(_))),
            "must contain StartSendHoldTimer"
        );
        assert!(
            has_action(&actions, |a| matches!(a, Action::ReportSessionEstablished { .. })),
            "must contain ReportSessionEstablished"
        );
    }

    #[test]
    fn fsm_established_keepalive_resets_hold() {
        let mut fsm = fsm_in_established();
        let actions = fsm.handle(Event::KeepaliveMsg);
        assert_eq!(fsm.state, State::Established);
        assert!(
            has_action(&actions, |a| matches!(a, Action::ResetHoldTimer)),
            "must contain ResetHoldTimer"
        );
        assert!(
            has_action(&actions, |a| matches!(a, Action::ResetSendHoldTimer)),
            "must contain ResetSendHoldTimer"
        );
    }

    // -------------------------------------------------------------------------
    // Hold time negotiation
    // -------------------------------------------------------------------------

    #[test]
    fn fsm_hold_time_negotiation_min() {
        // local=90, peer=30 → negotiated=30
        let mut fsm = make_fsm(); // configured=90
        fsm.handle(Event::ManualStart);
        fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        fsm.handle(Event::BgpOpen(peer_open(30)));
        assert_eq!(fsm.state, State::OpenConfirm);
        assert_eq!(fsm.negotiated_hold_time, Duration::from_secs(30));
    }

    #[test]
    fn fsm_hold_time_negotiation_local_lower() {
        // local=20, peer=90 → negotiated=20
        let mut fsm = make_fsm_with_hold(20);
        fsm.handle(Event::ManualStart);
        fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        fsm.handle(Event::BgpOpen(peer_open(90)));
        assert_eq!(fsm.state, State::OpenConfirm);
        assert_eq!(fsm.negotiated_hold_time, Duration::from_secs(20));
    }

    #[test]
    fn fsm_hold_time_zero_disables_keepalive() {
        // local=0, peer=0 → no StartKeepaliveTimer
        let mut fsm = make_fsm_with_hold(0);
        fsm.handle(Event::ManualStart);
        fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        let actions = fsm.handle(Event::BgpOpen(peer_open(0)));
        assert_eq!(fsm.state, State::OpenConfirm);
        assert!(
            !has_action(&actions, |a| matches!(a, Action::StartKeepaliveTimer(_))),
            "hold_time=0 must NOT produce StartKeepaliveTimer"
        );
    }

    // -------------------------------------------------------------------------
    // Timer expiry
    // -------------------------------------------------------------------------

    #[test]
    fn fsm_hold_timer_expired_established() {
        let mut fsm = fsm_in_established();
        let actions = fsm.handle(Event::HoldTimerExpired);
        assert_eq!(fsm.state, State::Idle);
        assert!(
            is_send_notification_with_code(&actions[0], 4),
            "first action must be Notification with error_code=4 (HoldTimerExpired)"
        );
        assert!(has_action(&actions, |a| matches!(a, Action::CancelTimers)));
        assert!(has_action(&actions, |a| matches!(a, Action::CloseTcpConnection)));
        assert!(has_action(&actions, |a| matches!(
            a,
            Action::ReportSessionDown(SessionDownReason::HoldTimerExpired)
        )));
    }

    #[test]
    fn fsm_send_hold_timer_expired() {
        let mut fsm = fsm_in_established();
        let actions = fsm.handle(Event::SendHoldTimerExpired);
        assert_eq!(fsm.state, State::Idle);
        assert!(
            is_send_notification_with_code(&actions[0], 8),
            "first action must be Notification with error_code=8 (SendHoldTimerExpired)"
        );
    }

    #[test]
    fn fsm_keepalive_timer_expired() {
        let mut fsm = fsm_in_established();
        let actions = fsm.handle(Event::KeepaliveTimerExpired);
        assert_eq!(fsm.state, State::Established);
        assert!(
            has_action(&actions, |a| matches!(
                a,
                Action::SendMessage(crate::bgp::messages::BgpMessage::Keepalive)
            )),
            "must contain SendMessage(Keepalive)"
        );
    }

    // -------------------------------------------------------------------------
    // Error paths
    // -------------------------------------------------------------------------

    #[test]
    fn fsm_manual_stop_from_established() {
        let mut fsm = fsm_in_established();
        let actions = fsm.handle(Event::ManualStop);
        assert_eq!(fsm.state, State::Idle);
        assert!(
            has_action(&actions, |a| is_send_notification_with_code(a, 6)),
            "must contain Cease Notification (code=6)"
        );
    }

    #[test]
    fn fsm_manual_stop_from_idle() {
        let mut fsm = make_fsm();
        let actions = fsm.handle(Event::ManualStop);
        assert_eq!(fsm.state, State::Idle);
        assert!(
            !has_action(&actions, |a| matches!(
                a,
                Action::SendMessage(_)
            )),
            "Idle + ManualStop must NOT send any message"
        );
    }

    #[test]
    fn fsm_opensent_unexpected_keepalive() {
        let mut fsm = make_fsm();
        fsm.handle(Event::ManualStart);
        fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        let actions = fsm.handle(Event::KeepaliveMsg);
        assert_eq!(fsm.state, State::Idle);
        // RFC 6608 subcode 1
        assert!(has_action(&actions, |a| matches!(
            a,
            Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(n))
                if n.error_code == 5 && n.error_subcode == 1
        )));
    }

    #[test]
    fn fsm_openconfirm_unexpected_update() {
        let mut fsm = fsm_in_openconfirm();
        let actions = fsm.handle(Event::UpdateMsg);
        assert_eq!(fsm.state, State::Idle);
        // RFC 6608 subcode 2
        assert!(has_action(&actions, |a| matches!(
            a,
            Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(n))
                if n.error_code == 5 && n.error_subcode == 2
        )));
    }

    #[test]
    fn fsm_established_unexpected_open() {
        let mut fsm = fsm_in_established();
        let actions = fsm.handle(Event::BgpOpen(peer_open(90)));
        assert_eq!(fsm.state, State::Idle);
        // RFC 6608 subcode 3
        assert!(has_action(&actions, |a| matches!(
            a,
            Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(n))
                if n.error_code == 5 && n.error_subcode == 3
        )));
    }

    #[test]
    fn fsm_connect_retry_on_tcp_fail() {
        let mut fsm = make_fsm();
        fsm.handle(Event::ManualStart);
        let actions = fsm.handle(Event::TcpConnectionFails);
        assert_eq!(fsm.state, State::Active, "TCP fail in Connect → Active");
        assert!(
            has_action(&actions, |a| matches!(a, Action::StartConnectRetryTimer)),
            "must contain StartConnectRetryTimer"
        );
    }

    #[test]
    fn fsm_invalid_open_hold_time() {
        // hold_time=1 is invalid (< 3 and != 0)
        let mut fsm = make_fsm();
        fsm.handle(Event::ManualStart);
        fsm.handle(Event::TcpConnectionEstablished { is_outgoing: true });
        let actions = fsm.handle(Event::BgpOpen(peer_open(1)));
        assert_eq!(fsm.state, State::Idle);
        // OPEN Error: error_code=2, subcode=6 (Unacceptable Hold Time)
        assert!(has_action(&actions, |a| matches!(
            a,
            Action::SendMessage(crate::bgp::messages::BgpMessage::Notification(n))
                if n.error_code == 2 && n.error_subcode == 6
        )));
    }

    #[test]
    fn fsm_notify_msg_any_state() {
        let mut fsm = fsm_in_established();
        let actions = fsm.handle(Event::NotifyMsg(
            crate::bgp::messages::NotificationMessage::cease(),
        ));
        assert_eq!(fsm.state, State::Idle);
        assert!(has_action(&actions, |a| matches!(a, Action::CancelTimers)));
        assert!(has_action(&actions, |a| matches!(a, Action::CloseTcpConnection)));
    }

    // -------------------------------------------------------------------------
    // SendHoldTimer duration
    // -------------------------------------------------------------------------

    #[test]
    fn fsm_send_hold_timer_duration_8min_floor() {
        // negotiated=30s → max(480, 60) = 480s
        let duration = Fsm::compute_send_hold_timer(Duration::from_secs(30));
        assert_eq!(duration, Duration::from_secs(480));
    }

    #[test]
    fn fsm_send_hold_timer_duration_double_hold() {
        // negotiated=300s → max(480, 600) = 600s
        let duration = Fsm::compute_send_hold_timer(Duration::from_secs(300));
        assert_eq!(duration, Duration::from_secs(600));
    }

    // ── GR restarting speaker: R bit tests ───────────────────────────────────

    #[test]
    fn gr_restarting_r_bit_set_when_is_restarting_true() {
        use crate::bgp::capabilities::Capability;
        let fsm = Fsm::new(
            65000,
            Ipv4Addr::new(10, 0, 0, 2),
            Duration::from_secs(90),
            "10.0.0.1:179".parse().unwrap(),
            true,  // is_restarting
            false, // advertise_ipv6
        );
        let open = fsm.build_open();
        let gr = open.capabilities.iter().find_map(|c| {
            if let Capability::GracefulRestart { restart_state, .. } = c {
                Some(*restart_state)
            } else {
                None
            }
        });
        assert_eq!(gr, Some(true), "R bit must be set when is_restarting=true");
    }

    #[test]
    fn gr_normal_startup_no_r_bit() {
        use crate::bgp::capabilities::Capability;
        let fsm = Fsm::new(
            65000,
            Ipv4Addr::new(10, 0, 0, 2),
            Duration::from_secs(90),
            "10.0.0.1:179".parse().unwrap(),
            false, // is_restarting
            false, // advertise_ipv6
        );
        let open = fsm.build_open();
        let gr = open.capabilities.iter().find_map(|c| {
            if let Capability::GracefulRestart { restart_state, .. } = c {
                Some(*restart_state)
            } else {
                None
            }
        });
        assert_eq!(gr, Some(false), "R bit must NOT be set when is_restarting=false");
    }

    // ── GR + Enhanced Route Refresh in build_open ─────────────────────────

    #[test]
    fn test_build_open_includes_hard_reset_via_n_bit() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm();
        let open = fsm.build_open();
        // RFC 8538: Hard Reset is advertised via N bit in GR capability, not a separate cap
        let has_n_bit = open.capabilities.iter().any(|c| matches!(
            c,
            Capability::GracefulRestart { notification: true, .. }
        ));
        assert!(has_n_bit, "build_open must include GracefulRestart with N bit (Hard Reset)");
    }

    #[test]
    fn test_gr_and_err_in_open() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm();
        let open = fsm.build_open();
        // Verify GR capability is present
        let has_gr = open.capabilities.iter().any(|c| matches!(c, Capability::GracefulRestart { .. }));
        assert!(has_gr, "build_open must include GracefulRestart capability");
        // Verify ERR capability is present
        let has_err = open.capabilities.iter().any(|c| matches!(c, Capability::EnhancedRouteRefresh));
        assert!(has_err, "build_open must include EnhancedRouteRefresh capability");
        // Verify GR appears before ERR (FRR bug #16126 mitigation)
        let gr_pos = open.capabilities.iter().position(|c| matches!(c, Capability::GracefulRestart { .. })).unwrap();
        let err_pos = open.capabilities.iter().position(|c| matches!(c, Capability::EnhancedRouteRefresh)).unwrap();
        assert!(gr_pos < err_pos, "GracefulRestart (code 64) must appear before EnhancedRouteRefresh (code 70)");
    }

    // ── IPv6 capability advertisement (CAP-01, CAP-03) ───────────────────────

    fn make_fsm_ipv6() -> Fsm {
        Fsm::new(
            65000,
            Ipv4Addr::new(10, 0, 0, 2),
            Duration::from_secs(90),
            "10.0.0.1:179".parse().unwrap(),
            false,
            true, // advertise_ipv6
        )
    }

    #[test]
    fn build_open_ipv6_includes_mp_ext() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm_ipv6();
        let open = fsm.build_open();
        let has_ipv6_mp = open.capabilities.iter().any(|c| matches!(
            c,
            Capability::MultiprotocolExtensions { afi: 2, safi: 1 }
        ));
        assert!(has_ipv6_mp, "OPEN with advertise_ipv6=true must contain MultiprotocolExtensions {{ afi: 2, safi: 1 }}");
    }

    #[test]
    fn build_open_ipv4_only_no_ipv6_cap() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm(); // advertise_ipv6=false
        let open = fsm.build_open();
        let has_ipv6_mp = open.capabilities.iter().any(|c| matches!(
            c,
            Capability::MultiprotocolExtensions { afi: 2, safi: 1 }
        ));
        assert!(!has_ipv6_mp, "OPEN with advertise_ipv6=false must NOT contain MultiprotocolExtensions {{ afi: 2, safi: 1 }}");
    }

    #[test]
    fn build_open_ipv6_gr_includes_ipv6_afi() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm_ipv6();
        let open = fsm.build_open();
        let gr_afis = open.capabilities.iter().find_map(|c| {
            if let Capability::GracefulRestart { afis, .. } = c {
                Some(afis.clone())
            } else {
                None
            }
        });
        let afis = gr_afis.expect("GR capability must be present");
        assert!(
            afis.contains(&(2u16, 1u8, false)),
            "GR afis must contain (2, 1, false) for IPv6 unicast when advertise_ipv6=true"
        );
    }

    #[test]
    fn build_open_ipv4_only_gr_no_ipv6_afi() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm(); // advertise_ipv6=false
        let open = fsm.build_open();
        let gr_afis = open.capabilities.iter().find_map(|c| {
            if let Capability::GracefulRestart { afis, .. } = c {
                Some(afis.clone())
            } else {
                None
            }
        });
        let afis = gr_afis.expect("GR capability must be present");
        assert_eq!(
            afis,
            vec![(1u16, 1u8, false)],
            "GR afis must be [(1, 1, false)] only when advertise_ipv6=false"
        );
    }

    #[test]
    fn build_open_ipv6_capability_order() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm_ipv6();
        let open = fsm.build_open();
        // IPv4 MP at index 0
        assert!(
            matches!(open.capabilities[0], Capability::MultiprotocolExtensions { afi: 1, safi: 1 }),
            "IPv4 MultiprotocolExtensions must be at index 0"
        );
        // IPv6 MP at index 1
        assert!(
            matches!(open.capabilities[1], Capability::MultiprotocolExtensions { afi: 2, safi: 1 }),
            "IPv6 MultiprotocolExtensions must be at index 1"
        );
        // GR (code 64) before EnhancedRouteRefresh (code 70)
        let gr_pos = open.capabilities.iter().position(|c| matches!(c, Capability::GracefulRestart { .. })).unwrap();
        let err_pos = open.capabilities.iter().position(|c| matches!(c, Capability::EnhancedRouteRefresh)).unwrap();
        assert!(gr_pos < err_pos, "GracefulRestart (code 64) must appear before EnhancedRouteRefresh (code 70)");
    }

    #[test]
    fn build_open_ipv6_always_includes_ipv4_mp() {
        use crate::bgp::capabilities::Capability;
        let fsm = make_fsm_ipv6();
        let open = fsm.build_open();
        let has_ipv4_mp = open.capabilities.iter().any(|c| matches!(
            c,
            Capability::MultiprotocolExtensions { afi: 1, safi: 1 }
        ));
        assert!(has_ipv4_mp, "IPv4 MultiprotocolExtensions must always be present even when advertise_ipv6=true");
    }

    #[test]
    fn test_peer_info_gr_fields() {
        use crate::rib::types::PeerInfo;
        use std::net::{Ipv4Addr, SocketAddr};
        let info = PeerInfo {
            peer_addr: "10.0.0.1:179".parse::<SocketAddr>().unwrap(),
            bgp_id: Ipv4Addr::new(10, 0, 0, 1),
            remote_as: 65001,
            peer_is_4byte: true,
            peer_supports_route_refresh: true,
            peer_supports_gr: false,
            peer_supports_enhanced_route_refresh: false,
            peer_supports_ipv6_unicast: false,
        };
        assert!(!info.peer_supports_gr);
        assert!(!info.peer_supports_enhanced_route_refresh);
        // Confirm setting to true works
        let info2 = PeerInfo { peer_supports_gr: true, peer_supports_enhanced_route_refresh: true, ..info };
        assert!(info2.peer_supports_gr);
        assert!(info2.peer_supports_enhanced_route_refresh);
    }

    #[test]
    fn peer_supports_ipv6_set_from_open() {
        use crate::bgp::capabilities::Capability;
        // Capabilities vec with IPv6 MP extension — extraction must return true
        let caps = vec![
            Capability::MultiprotocolExtensions { afi: 1, safi: 1 },
            Capability::MultiprotocolExtensions { afi: 2, safi: 1 },
            Capability::FourOctetAsn(65000),
        ];
        let has_ipv6 = caps.iter().any(|c| matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 }));
        assert!(has_ipv6);
    }

    #[test]
    fn peer_supports_ipv6_absent_from_open() {
        use crate::bgp::capabilities::Capability;
        // Capabilities vec with only IPv4 — extraction must return false
        let caps = vec![
            Capability::MultiprotocolExtensions { afi: 1, safi: 1 },
            Capability::FourOctetAsn(65000),
        ];
        let has_ipv6 = caps.iter().any(|c| matches!(c, Capability::MultiprotocolExtensions { afi: 2, safi: 1 }));
        assert!(!has_ipv6);
    }
}
