use super::packet::BfdPacket;
use std::net::IpAddr;
use tokio::time::Instant;

/// BFD session state (RFC 5880 §4.1, State field).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BfdState {
    AdminDown,
    Down,
    Init,
    Up,
}

impl BfdState {
    /// Convert to 2-bit wire value used in BFD packets.
    #[allow(clippy::wrong_self_convention)]
    pub(crate) fn to_wire(&self) -> u8 {
        match self {
            BfdState::AdminDown => 0,
            BfdState::Down => 1,
            BfdState::Init => 2,
            BfdState::Up => 3,
        }
    }

    /// Parse from 2-bit wire value. Returns None for values > 3 (impossible with 2-bit mask, but safe).
    pub(crate) fn from_wire(v: u8) -> Option<Self> {
        match v & 0x3 {
            0 => Some(BfdState::AdminDown),
            1 => Some(BfdState::Down),
            2 => Some(BfdState::Init),
            3 => Some(BfdState::Up),
            _ => None,
        }
    }
}

/// BFD asynchronous mode session (RFC 5880 §6).
///
/// Tracks state machine, discriminators, negotiated timers, and packet counters.
pub(crate) struct BfdSession {
    /// Remote peer address.
    pub peer_addr: IpAddr,
    /// Locally assigned discriminator (nonzero, unique per session).
    pub local_discriminator: u32,
    /// Remote discriminator — 0 until first packet received.
    pub remote_discriminator: u32,
    /// Current FSM state.
    pub state: BfdState,
    /// Local desired min TX interval in microseconds (default 300_000).
    pub desired_min_tx_us: u32,
    /// Local required min RX interval in microseconds (default 300_000).
    pub required_min_rx_us: u32,
    /// Local detection multiplier (default 3).
    pub detect_mult: u8,
    /// Remote's desired min TX interval (from last received packet).
    pub remote_desired_min_tx_us: u32,
    /// Remote's required min RX interval (from last received packet).
    pub remote_required_min_rx_us: u32,
    /// Remote's detection multiplier.
    pub remote_detect_mult: u8,
    /// Total packets sent by this session.
    pub packets_sent: u64,
    /// Total packets received for this session.
    pub packets_received: u64,
    /// Timestamp of the last received packet (for detection timer).
    pub last_rx: Option<Instant>,
}

impl BfdSession {
    /// Create a new BFD session in Down state with RFC-recommended default timers.
    ///
    /// - desired_min_tx = 300_000 µs (300 ms)
    /// - required_min_rx = 300_000 µs (300 ms)
    /// - detect_mult = 3
    pub(crate) fn new(peer_addr: IpAddr, local_disc: u32) -> Self {
        Self {
            peer_addr,
            local_discriminator: local_disc,
            remote_discriminator: 0,
            state: BfdState::Down,
            desired_min_tx_us: 300_000,
            required_min_rx_us: 300_000,
            detect_mult: 3,
            remote_desired_min_tx_us: 0,
            remote_required_min_rx_us: 0,
            remote_detect_mult: 0,
            packets_sent: 0,
            packets_received: 0,
            last_rx: None,
        }
    }

    /// Compute the agreed TX interval per RFC 5880 §6.8.2:
    ///   agreed_tx = max(local_desired_min_tx, remote_required_min_rx)
    pub(crate) fn agreed_tx_interval_us(&self) -> u32 {
        self.desired_min_tx_us.max(self.remote_required_min_rx_us)
    }

    /// Compute the detection time per RFC 5880 §6.8.4:
    ///   If remote_detect_mult > 0:
    ///     detect_time = remote_detect_mult * max(required_min_rx, remote_desired_min_tx)
    ///   Else:
    ///     detect_time = detect_mult * agreed_tx_interval
    pub(crate) fn detection_time_us(&self) -> u32 {
        if self.remote_detect_mult > 0 {
            self.remote_detect_mult as u32
                * self.required_min_rx_us.max(self.remote_desired_min_tx_us)
        } else {
            self.detect_mult as u32 * self.agreed_tx_interval_us()
        }
    }

    /// Process an incoming BFD control packet and advance the state machine (RFC 5880 §6.2).
    ///
    /// Returns Some(new_state) if state changed, None if unchanged.
    /// The caller must handle BfdState::Down to signal a BFD down event.
    pub(crate) fn process_packet(&mut self, pkt: &BfdPacket) -> Option<BfdState> {
        // Update remote discriminator from incoming My Discriminator
        self.remote_discriminator = pkt.my_discriminator;

        // Update remote timer values
        self.remote_desired_min_tx_us = pkt.desired_min_tx_interval;
        self.remote_required_min_rx_us = pkt.required_min_rx_interval;
        self.remote_detect_mult = pkt.detect_mult;

        let old_state = self.state;
        let remote_state = BfdState::from_wire(pkt.state)?;

        // RFC 5880 §6.2 state machine transitions
        let new_state = match (self.state, remote_state) {
            (BfdState::Down, BfdState::Down) => BfdState::Init,
            (BfdState::Down, BfdState::Init) => BfdState::Up,
            (BfdState::Init, BfdState::Init) => BfdState::Up,
            (BfdState::Init, BfdState::Up) => BfdState::Up,
            (BfdState::Up, BfdState::Down) => BfdState::Down,
            (BfdState::AdminDown, _) => BfdState::AdminDown, // no transition from AdminDown
            _ => self.state,                                 // no change
        };

        self.state = new_state;
        self.packets_received += 1;
        // Reset detection timer on every received packet (RFC 5880 §6.8.4)
        self.last_rx = Some(Instant::now());

        if new_state != old_state {
            Some(new_state)
        } else {
            None
        }
    }

    /// Build an outgoing BFD control packet reflecting current session state.
    pub(crate) fn make_control_packet(&self) -> BfdPacket {
        BfdPacket {
            version: 1,
            diag: 0,
            state: self.state.to_wire(),
            poll: false,
            final_: false,
            detect_mult: self.detect_mult,
            my_discriminator: self.local_discriminator,
            your_discriminator: self.remote_discriminator,
            desired_min_tx_interval: self.desired_min_tx_us,
            required_min_rx_interval: self.required_min_rx_us,
            required_min_echo_rx_interval: 0,
        }
    }

    /// Transition to AdminDown state (operator-initiated shutdown).
    pub(crate) fn set_admin_down(&mut self) {
        self.state = BfdState::AdminDown;
    }

    /// Transition from AdminDown back to Down (restart handshake).
    pub(crate) fn set_admin_up(&mut self) {
        self.state = BfdState::Down;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pkt(state: BfdState, my_disc: u32, your_disc: u32) -> BfdPacket {
        BfdPacket {
            version: 1,
            diag: 0,
            state: state.to_wire(),
            poll: false,
            final_: false,
            detect_mult: 3,
            my_discriminator: my_disc,
            your_discriminator: your_disc,
            desired_min_tx_interval: 300_000,
            required_min_rx_interval: 300_000,
            required_min_echo_rx_interval: 0,
        }
    }

    #[test]
    fn test_state_machine_down_down_goes_init() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 1);
        assert_eq!(sess.state, BfdState::Down);
        let pkt = make_pkt(BfdState::Down, 100, 1);
        let result = sess.process_packet(&pkt);
        assert_eq!(sess.state, BfdState::Init);
        assert_eq!(result, Some(BfdState::Init));
    }

    #[test]
    fn test_state_machine_init_up_goes_up() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 1);
        // Manually set to Init
        sess.state = BfdState::Init;
        let pkt = make_pkt(BfdState::Up, 100, 1);
        let result = sess.process_packet(&pkt);
        assert_eq!(sess.state, BfdState::Up);
        assert_eq!(result, Some(BfdState::Up));
    }

    #[test]
    fn test_state_machine_init_init_goes_up() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 1);
        sess.state = BfdState::Init;
        let pkt = make_pkt(BfdState::Init, 100, 1);
        let result = sess.process_packet(&pkt);
        assert_eq!(sess.state, BfdState::Up);
        assert_eq!(result, Some(BfdState::Up));
    }

    #[test]
    fn test_state_machine_up_down_goes_down() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 1);
        sess.state = BfdState::Up;
        let pkt = make_pkt(BfdState::Down, 100, 1);
        let result = sess.process_packet(&pkt);
        assert_eq!(sess.state, BfdState::Down);
        assert_eq!(result, Some(BfdState::Down));
    }

    #[test]
    fn test_state_machine_admin_down_no_transition() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 1);
        sess.state = BfdState::AdminDown;
        // Receiving any state while AdminDown should not change state
        let pkt = make_pkt(BfdState::Init, 100, 1);
        let result = sess.process_packet(&pkt);
        assert_eq!(sess.state, BfdState::AdminDown);
        assert_eq!(result, None);
    }

    #[test]
    fn test_agreed_tx_interval() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 1);
        // local desired=300_000, remote required=0 → max = 300_000
        assert_eq!(sess.agreed_tx_interval_us(), 300_000);

        // Remote requires 500_000 → max becomes 500_000
        sess.remote_required_min_rx_us = 500_000;
        assert_eq!(sess.agreed_tx_interval_us(), 500_000);

        // Local desired=600_000, remote required=500_000 → max = 600_000
        sess.desired_min_tx_us = 600_000;
        assert_eq!(sess.agreed_tx_interval_us(), 600_000);
    }

    #[test]
    fn test_detection_time() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 1);
        // remote_detect_mult=0: uses local detect_mult * agreed_tx
        // detect_mult=3, agreed_tx=300_000 → detection_time = 900_000
        assert_eq!(sess.detection_time_us(), 900_000);

        // Set remote_detect_mult=5, remote_desired_min_tx=200_000, required_min_rx=300_000
        // → 5 * max(300_000, 200_000) = 5 * 300_000 = 1_500_000
        sess.remote_detect_mult = 5;
        sess.remote_desired_min_tx_us = 200_000;
        sess.required_min_rx_us = 300_000;
        assert_eq!(sess.detection_time_us(), 1_500_000);
    }

    #[test]
    fn test_bfd_state_wire_roundtrip() {
        for state in [
            BfdState::AdminDown,
            BfdState::Down,
            BfdState::Init,
            BfdState::Up,
        ] {
            let wire = state.to_wire();
            let parsed = BfdState::from_wire(wire).expect("from_wire should succeed");
            assert_eq!(parsed, state);
        }
    }

    #[test]
    fn test_make_control_packet_reflects_state() {
        let mut sess = BfdSession::new("10.0.0.1".parse().unwrap(), 42);
        sess.state = BfdState::Init;
        sess.remote_discriminator = 100;
        let pkt = sess.make_control_packet();
        assert_eq!(pkt.state, BfdState::Init.to_wire());
        assert_eq!(pkt.my_discriminator, 42);
        assert_eq!(pkt.your_discriminator, 100);
        assert_eq!(pkt.detect_mult, 3);
    }
}
