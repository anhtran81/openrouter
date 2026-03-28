/// BFD control packet codec — RFC 5880 §4.1 mandatory section (24 bytes).
///
/// Wire layout:
///   byte 0: Vers (3 bits, =1) | Diag (5 bits)
///   byte 1: Sta (2 bits) | P | F | C | A | D | M (flags)
///   byte 2: Detect Mult
///   byte 3: Length (=24 for mandatory section)
///   bytes  4-7:  My Discriminator
///   bytes  8-11: Your Discriminator
///   bytes 12-15: Desired Min TX Interval (µs)
///   bytes 16-19: Required Min RX Interval (µs)
///   bytes 20-23: Required Min Echo RX Interval (µs, always 0 in async mode)
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BfdPacket {
    pub version: u8,
    pub diag: u8,
    /// State numeric value: 0=AdminDown, 1=Down, 2=Init, 3=Up
    pub state: u8,
    pub poll: bool,
    pub final_: bool,
    pub detect_mult: u8,
    pub my_discriminator: u32,
    pub your_discriminator: u32,
    /// Desired Min TX Interval in microseconds
    pub desired_min_tx_interval: u32,
    /// Required Min RX Interval in microseconds
    pub required_min_rx_interval: u32,
    /// Required Min Echo RX Interval in microseconds (0 = no echo)
    pub required_min_echo_rx_interval: u32,
}

impl BfdPacket {
    /// Encode to 24-byte big-endian wire format (RFC 5880 §4.1).
    pub(crate) fn encode(&self) -> [u8; 24] {
        let mut buf = [0u8; 24];
        // byte 0: version (3 bits, =1) | diag (5 bits)
        buf[0] = (1u8 << 5) | (self.diag & 0x1f);
        // byte 1: state (2 bits 7-6) | poll (bit 5) | final (bit 4) | rest 0
        buf[1] = ((self.state & 0x3) << 6)
            | (if self.poll { 1 << 5 } else { 0 })
            | (if self.final_ { 1 << 4 } else { 0 });
        // byte 2: detect_mult
        buf[2] = self.detect_mult;
        // byte 3: length = 24 (mandatory section only)
        buf[3] = 24;
        // bytes 4-7: my_discriminator
        buf[4..8].copy_from_slice(&self.my_discriminator.to_be_bytes());
        // bytes 8-11: your_discriminator
        buf[8..12].copy_from_slice(&self.your_discriminator.to_be_bytes());
        // bytes 12-15: desired_min_tx_interval
        buf[12..16].copy_from_slice(&self.desired_min_tx_interval.to_be_bytes());
        // bytes 16-19: required_min_rx_interval
        buf[16..20].copy_from_slice(&self.required_min_rx_interval.to_be_bytes());
        // bytes 20-23: required_min_echo_rx_interval
        buf[20..24].copy_from_slice(&self.required_min_echo_rx_interval.to_be_bytes());
        buf
    }

    /// Decode from wire bytes. Returns None if:
    ///   - buf.len() < 24
    ///   - version field != 1
    ///   - length field < 24
    pub(crate) fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < 24 {
            return None;
        }
        let version = (buf[0] >> 5) & 0x7;
        if version != 1 {
            return None;
        }
        let length = buf[3] as usize;
        if length < 24 {
            return None;
        }
        let diag = buf[0] & 0x1f;
        let state = (buf[1] >> 6) & 0x3;
        let poll = (buf[1] & (1 << 5)) != 0;
        let final_ = (buf[1] & (1 << 4)) != 0;
        let detect_mult = buf[2];
        let my_discriminator = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
        let your_discriminator = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
        let desired_min_tx_interval = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
        let required_min_rx_interval = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
        let required_min_echo_rx_interval =
            u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
        Some(Self {
            version,
            diag,
            state,
            poll,
            final_,
            detect_mult,
            my_discriminator,
            your_discriminator,
            desired_min_tx_interval,
            required_min_rx_interval,
            required_min_echo_rx_interval,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_packet() -> BfdPacket {
        BfdPacket {
            version: 1,
            diag: 0,
            state: 3, // Up
            poll: false,
            final_: false,
            detect_mult: 3,
            my_discriminator: 0x12345678,
            your_discriminator: 0xdeadbeef,
            desired_min_tx_interval: 300_000,
            required_min_rx_interval: 300_000,
            required_min_echo_rx_interval: 0,
        }
    }

    #[test]
    fn test_encode_decode_roundtrip() {
        let pkt = make_test_packet();
        let encoded = pkt.encode();
        assert_eq!(encoded.len(), 24);
        let decoded = BfdPacket::decode(&encoded).expect("should decode");
        assert_eq!(decoded.version, pkt.version);
        assert_eq!(decoded.diag, pkt.diag);
        assert_eq!(decoded.state, pkt.state);
        assert_eq!(decoded.poll, pkt.poll);
        assert_eq!(decoded.final_, pkt.final_);
        assert_eq!(decoded.detect_mult, pkt.detect_mult);
        assert_eq!(decoded.my_discriminator, pkt.my_discriminator);
        assert_eq!(decoded.your_discriminator, pkt.your_discriminator);
        assert_eq!(decoded.desired_min_tx_interval, pkt.desired_min_tx_interval);
        assert_eq!(
            decoded.required_min_rx_interval,
            pkt.required_min_rx_interval
        );
        assert_eq!(
            decoded.required_min_echo_rx_interval,
            pkt.required_min_echo_rx_interval
        );
    }

    #[test]
    fn test_decode_rejects_short_buffer() {
        let pkt = make_test_packet();
        let encoded = pkt.encode();
        // 20-byte buffer — too short
        let result = BfdPacket::decode(&encoded[..20]);
        assert!(
            result.is_none(),
            "should reject buffer shorter than 24 bytes"
        );
    }

    #[test]
    fn test_decode_rejects_wrong_version() {
        let pkt = make_test_packet();
        let mut encoded = pkt.encode();
        // Overwrite byte 0 with version=0 (top 3 bits = 0, keep diag=0)
        encoded[0] = 0x00;
        let result = BfdPacket::decode(&encoded);
        assert!(result.is_none(), "should reject version != 1");
    }

    #[test]
    fn test_encode_state_bits() {
        // state=3 (Up) should occupy bits 7-6 of byte 1
        let mut pkt = make_test_packet();
        pkt.state = 3; // Up
        let encoded = pkt.encode();
        let state_bits = (encoded[1] >> 6) & 0x3;
        assert_eq!(state_bits, 3, "state bits should be 0b11 for Up state");

        pkt.state = 1; // Down
        let encoded = pkt.encode();
        let state_bits = (encoded[1] >> 6) & 0x3;
        assert_eq!(state_bits, 1, "state bits should be 0b01 for Down state");

        pkt.state = 2; // Init
        let encoded = pkt.encode();
        let state_bits = (encoded[1] >> 6) & 0x3;
        assert_eq!(state_bits, 2, "state bits should be 0b10 for Init state");
    }

    #[test]
    fn test_encode_poll_final_bits() {
        let mut pkt = make_test_packet();
        pkt.poll = true;
        pkt.final_ = false;
        let encoded = pkt.encode();
        assert_ne!(encoded[1] & (1 << 5), 0, "poll bit should be set");
        assert_eq!(encoded[1] & (1 << 4), 0, "final bit should be clear");

        pkt.poll = false;
        pkt.final_ = true;
        let encoded = pkt.encode();
        assert_eq!(encoded[1] & (1 << 5), 0, "poll bit should be clear");
        assert_ne!(encoded[1] & (1 << 4), 0, "final bit should be set");
    }

    #[test]
    fn test_decode_length_field_validation() {
        let pkt = make_test_packet();
        let mut encoded = pkt.encode();
        // Set length field to 23 (too short)
        encoded[3] = 23;
        let result = BfdPacket::decode(&encoded);
        assert!(result.is_none(), "should reject length < 24");
    }
}
