use openrouter::bgp::fsm::{Event, Fsm, State};
use std::net::SocketAddr;
use std::time::Duration;

/// Verifies SES-10: hold timer expiry on peer A does not affect peer B.
/// Drives two FSMs independently through ManualStart → OpenSent → simulate HoldTimerExpired on A.
/// Peer B's FSM remains in its previous state — not affected by A's transition.
#[tokio::test]
async fn test_peer_isolation_hold_timer() {
    let peer_a_addr: SocketAddr = "10.0.0.1:179".parse().unwrap();
    let peer_b_addr: SocketAddr = "10.0.0.2:179".parse().unwrap();
    let local_bgp_id: std::net::Ipv4Addr = "10.0.0.3".parse().unwrap();

    let mut fsm_a = Fsm::new(
        65000,
        local_bgp_id,
        Duration::from_secs(90),
        peer_a_addr,
        false,
        false,
        None,
        false,
        false,
        false,
    );
    let mut fsm_b = Fsm::new(
        65000,
        local_bgp_id,
        Duration::from_secs(90),
        peer_b_addr,
        false,
        false,
        None,
        false,
        false,
        false,
    );

    // Advance both FSMs to OpenSent
    fsm_a.handle(Event::ManualStart);
    fsm_a.handle(Event::TcpConnectionEstablished { is_outgoing: true });
    assert_eq!(fsm_a.state, State::OpenSent);

    fsm_b.handle(Event::ManualStart);
    fsm_b.handle(Event::TcpConnectionEstablished { is_outgoing: true });
    assert_eq!(fsm_b.state, State::OpenSent);

    // Fire HoldTimerExpired on peer A
    fsm_a.handle(Event::HoldTimerExpired);
    assert_eq!(
        fsm_a.state,
        State::Idle,
        "peer A must be Idle after hold timer expiry"
    );

    // Peer B must be unaffected
    assert_eq!(
        fsm_b.state,
        State::OpenSent,
        "peer B must remain in OpenSent — not affected by peer A's timer"
    );
}
