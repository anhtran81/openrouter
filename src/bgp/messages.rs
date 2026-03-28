use crate::bgp::capabilities::{
    encode_capabilities, parse_capabilities, Capability, CapabilityError,
};
use std::net::Ipv4Addr;

pub(crate) const BGP_MARKER: [u8; 16] = [0xFF; 16];
pub(crate) const BGP_HEADER_LEN: usize = 19;
pub(crate) const BGP_MAX_MSG_LEN: usize = 4096;
pub(crate) const AS_TRANS: u16 = 23456;

/// BGP message type codes (RFC 4271 §4.1)
const MSG_TYPE_OPEN: u8 = 1;
const MSG_TYPE_UPDATE: u8 = 2;
const MSG_TYPE_NOTIFICATION: u8 = 3;
const MSG_TYPE_KEEPALIVE: u8 = 4;
/// RFC 2918: Route Refresh message type
const MSG_TYPE_ROUTE_REFRESH: u8 = 5;

/// RFC 2918 / RFC 7313 Route Refresh message.
///
/// Wire format: 2 bytes AFI, 1 byte subtype (RFC 7313), 1 byte SAFI.
/// Subtype 0 = normal Route Refresh, 1 = BoRR, 2 = EoRR.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteRefreshMessage {
    pub afi: u16,
    pub subtype: u8,
    pub safi: u8,
}

impl RouteRefreshMessage {
    /// Normal Route Refresh for IPv4 unicast (AFI=1, subtype=0, SAFI=1).
    pub(crate) fn ipv4_unicast() -> Self {
        Self {
            afi: 1,
            subtype: 0,
            safi: 1,
        }
    }

    /// Beginning of Route Refresh (BoRR) marker — RFC 7313.
    pub(crate) fn borr() -> Self {
        Self {
            afi: 1,
            subtype: 1,
            safi: 1,
        }
    }

    /// End of Route Refresh (EoRR) marker — RFC 7313.
    pub(crate) fn eorr() -> Self {
        Self {
            afi: 1,
            subtype: 2,
            safi: 1,
        }
    }

    /// Encode to 4-byte wire format: AFI (big-endian, 2 bytes), subtype (1 byte), SAFI (1 byte).
    pub(crate) fn encode(&self) -> Vec<u8> {
        vec![
            (self.afi >> 8) as u8,
            (self.afi & 0xFF) as u8,
            self.subtype,
            self.safi,
        ]
    }

    /// Decode from wire bytes. Requires at least 4 bytes.
    pub(crate) fn decode(data: &[u8]) -> Result<Self, BgpMessageError> {
        if data.len() < 4 {
            return Err(BgpMessageError::Truncated);
        }
        Ok(Self {
            afi: u16::from_be_bytes([data[0], data[1]]),
            subtype: data[2],
            safi: data[3],
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BgpMessage {
    Open(OpenMessage),
    Update(Vec<u8>), // opaque in Phase 1 — Phase 2 will parse UPDATE body
    Keepalive,
    Notification(NotificationMessage),
    RouteRefresh(RouteRefreshMessage),
}

impl BgpMessage {
    /// Encode a BGP message to bytes (header + payload).
    pub(crate) fn encode(&self) -> Vec<u8> {
        let (msg_type, payload) = match self {
            BgpMessage::Open(msg) => (MSG_TYPE_OPEN, msg.encode()),
            BgpMessage::Update(data) => (MSG_TYPE_UPDATE, data.clone()),
            BgpMessage::Keepalive => (MSG_TYPE_KEEPALIVE, vec![]),
            BgpMessage::Notification(msg) => (MSG_TYPE_NOTIFICATION, msg.encode()),
            BgpMessage::RouteRefresh(msg) => (MSG_TYPE_ROUTE_REFRESH, msg.encode()),
        };
        let total_len = BGP_HEADER_LEN + payload.len();
        let mut buf = Vec::with_capacity(total_len);
        buf.extend_from_slice(&BGP_MARKER);
        buf.extend_from_slice(&(total_len as u16).to_be_bytes());
        buf.push(msg_type);
        buf.extend_from_slice(&payload);
        buf
    }

    /// Decode a BGP message from a type byte and payload slice.
    /// Called by BgpCodec after the header has been parsed.
    pub(crate) fn decode(msg_type: u8, payload: &[u8]) -> Result<Self, BgpMessageError> {
        match msg_type {
            MSG_TYPE_OPEN => Ok(BgpMessage::Open(OpenMessage::decode(payload)?)),
            MSG_TYPE_UPDATE => Ok(BgpMessage::Update(payload.to_vec())),
            MSG_TYPE_KEEPALIVE => Ok(BgpMessage::Keepalive),
            MSG_TYPE_NOTIFICATION => Ok(BgpMessage::Notification(NotificationMessage::decode(
                payload,
            )?)),
            MSG_TYPE_ROUTE_REFRESH => Ok(BgpMessage::RouteRefresh(RouteRefreshMessage::decode(
                payload,
            )?)),
            unknown => Err(BgpMessageError::UnknownType(unknown)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenMessage {
    pub version: u8,      // must be 4
    pub my_as: u16,       // 2-byte wire field; use AS_TRANS if local_as > 65535
    pub hold_time: u16,   // seconds
    pub bgp_id: Ipv4Addr, // router identifier
    pub capabilities: Vec<Capability>,
}

impl OpenMessage {
    pub(crate) fn new(
        local_as: u32,
        hold_time: u16,
        bgp_id: Ipv4Addr,
        capabilities: Vec<Capability>,
    ) -> Self {
        Self {
            version: 4,
            my_as: if local_as > 65535 {
                AS_TRANS
            } else {
                local_as as u16
            },
            hold_time,
            bgp_id,
            capabilities,
        }
    }

    /// Encode to bytes (payload after header).
    /// Wire format (RFC 4271 §4.2):
    ///   1 byte version
    ///   2 bytes my_as
    ///   2 bytes hold_time
    ///   4 bytes bgp_id
    ///   1 byte opt_params_len
    ///   N bytes optional parameters
    pub(crate) fn encode(&self) -> Vec<u8> {
        let opt_params = encode_capabilities(&self.capabilities);
        let mut buf = Vec::with_capacity(10 + opt_params.len());
        buf.push(self.version);
        buf.extend_from_slice(&self.my_as.to_be_bytes());
        buf.extend_from_slice(&self.hold_time.to_be_bytes());
        buf.extend_from_slice(&self.bgp_id.octets());
        buf.push(opt_params.len() as u8);
        buf.extend_from_slice(&opt_params);
        buf
    }

    /// Decode from payload bytes (after header).
    pub(crate) fn decode(data: &[u8]) -> Result<Self, BgpMessageError> {
        // Minimum OPEN payload: 1 (version) + 2 (my_as) + 2 (hold_time) + 4 (bgp_id) + 1 (opt_len) = 10
        if data.len() < 10 {
            return Err(BgpMessageError::Truncated);
        }
        let version = data[0];
        if version != 4 {
            return Err(BgpMessageError::UnsupportedVersion(version));
        }
        let my_as = u16::from_be_bytes([data[1], data[2]]);
        let hold_time = u16::from_be_bytes([data[3], data[4]]);
        // RFC 4271: hold time of 1 or 2 is invalid
        if hold_time == 1 || hold_time == 2 {
            return Err(BgpMessageError::InvalidHoldTime(hold_time));
        }
        let bgp_id = Ipv4Addr::new(data[5], data[6], data[7], data[8]);
        let opt_params_len = data[9] as usize;
        if data.len() < 10 + opt_params_len {
            return Err(BgpMessageError::Truncated);
        }
        let opt_params = &data[10..10 + opt_params_len];
        let capabilities = parse_capabilities(opt_params)?;
        Ok(OpenMessage {
            version,
            my_as,
            hold_time,
            bgp_id,
            capabilities,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationMessage {
    pub error_code: u8,
    pub error_subcode: u8,
    pub data: Vec<u8>,
}

impl NotificationMessage {
    /// Error code 4 = Hold Timer Expired (RFC 4271 §4.5)
    pub(crate) fn hold_timer_expired() -> Self {
        Self {
            error_code: 4,
            error_subcode: 0,
            data: vec![],
        }
    }

    /// Error code 8 = Send Hold Timer Expired (RFC 9687 §5.1)
    pub(crate) fn send_hold_timer_expired() -> Self {
        Self {
            error_code: 8,
            error_subcode: 0,
            data: vec![],
        }
    }

    /// Error code 6, subcode 4 = Administrative Reset (RFC 4271 Cease)
    pub(crate) fn cease() -> Self {
        Self {
            error_code: 6,
            error_subcode: 4,
            data: vec![],
        }
    }

    /// Error code 5, subcode N = FSM error with RFC 6608 subcode
    pub(crate) fn fsm_error(subcode: u8) -> Self {
        Self {
            error_code: 5,
            error_subcode: subcode,
            data: vec![],
        }
    }

    /// RFC 8538: Hard Reset — error code 6, subcode 6 (Cease / Hard Reset).
    #[allow(dead_code)]
    pub(crate) fn hard_reset() -> Self {
        Self {
            error_code: 6,
            error_subcode: 6,
            data: vec![],
        }
    }

    /// Returns true if this NOTIFICATION is a Hard Reset (RFC 8538: code=6, subcode=6).
    pub(crate) fn is_hard_reset(&self) -> bool {
        self.error_code == 6 && self.error_subcode == 6
    }

    /// RFC 9384: BFD Down — error code 6 (Cease), subcode 10.
    pub(crate) fn bfd_down() -> Self {
        Self {
            error_code: 6,
            error_subcode: 10,
            data: vec![],
        }
    }

    /// RFC 9234 §5: Role Mismatch — error code 2 (OPEN Message Error), subcode 11.
    /// Sent when the received BGP Role capability value is incompatible with the local role.
    /// Only used when strict_mode = true on either end.
    pub(crate) fn role_mismatch() -> Self {
        Self {
            error_code: 2,
            error_subcode: 11,
            data: vec![],
        }
    }

    /// RFC 9003: Administrative Shutdown with optional UTF-8 reason.
    /// Wire: error_code=6, error_subcode=2, data = [reason_len (1 byte)] ++ reason_bytes.
    /// Reason is truncated to 255 bytes at a valid UTF-8 character boundary.
    pub(crate) fn administrative_shutdown_with_reason(reason: &str) -> Self {
        let bytes = reason.as_bytes();
        let len = if bytes.len() <= 255 {
            bytes.len()
        } else {
            let mut end = 255;
            while end > 0 && !reason.is_char_boundary(end) {
                end -= 1;
            }
            end
        };
        let mut data = Vec::with_capacity(1 + len);
        data.push(len as u8);
        data.extend_from_slice(&bytes[..len]);
        Self {
            error_code: 6,
            error_subcode: 2,
            data,
        }
    }

    /// RFC 9003: Administrative Reset with optional UTF-8 reason (subcode 4).
    #[allow(dead_code)]
    pub(crate) fn administrative_reset_with_reason(reason: &str) -> Self {
        let mut msg = Self::administrative_shutdown_with_reason(reason);
        msg.error_subcode = 4;
        msg
    }

    /// RFC 9003: Decode shutdown reason from Cease NOTIFICATION data.
    /// Returns Some(reason) if error_code=6, subcode in {2,4}, data has valid length+UTF-8.
    pub(crate) fn shutdown_reason(&self) -> Option<String> {
        if self.error_code != 6 {
            return None;
        }
        if self.error_subcode != 2 && self.error_subcode != 4 {
            return None;
        }
        if self.data.is_empty() {
            return None;
        }
        let reason_len = self.data[0] as usize;
        if self.data.len() < 1 + reason_len {
            return None;
        }
        std::str::from_utf8(&self.data[1..1 + reason_len])
            .ok()
            .map(|s| s.to_string())
    }

    /// Encode to bytes (payload after header).
    /// Wire format: 1 byte error_code, 1 byte error_subcode, N bytes data
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(2 + self.data.len());
        buf.push(self.error_code);
        buf.push(self.error_subcode);
        buf.extend_from_slice(&self.data);
        buf
    }

    /// Decode from payload bytes (after header).
    pub(crate) fn decode(data: &[u8]) -> Result<Self, BgpMessageError> {
        if data.len() < 2 {
            return Err(BgpMessageError::Truncated);
        }
        Ok(NotificationMessage {
            error_code: data[0],
            error_subcode: data[1],
            data: data[2..].to_vec(),
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BgpMessageError {
    #[error("truncated message")]
    Truncated,
    #[error("unsupported BGP version: {0}")]
    UnsupportedVersion(u8),
    #[error("invalid hold time: {0}")]
    InvalidHoldTime(u16),
    #[error("unknown message type: {0}")]
    UnknownType(u8),
    #[error("capabilities parse error")]
    CapabilitiesError(#[from] CapabilityError),
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Route Refresh tests (Task 1) ──────────────────────────────────────────

    #[test]
    fn route_refresh_ipv4_unicast_encodes_correctly() {
        let msg = RouteRefreshMessage::ipv4_unicast();
        // AFI=1 (0x00 0x01), subtype=0 (0x00), SAFI=1 (0x01)
        assert_eq!(msg.encode(), vec![0x00, 0x01, 0x00, 0x01]);
    }

    #[test]
    fn route_refresh_borr_encodes_correctly() {
        let msg = RouteRefreshMessage::borr();
        // AFI=1 (0x00 0x01), subtype=1 (0x01), SAFI=1 (0x01)
        assert_eq!(msg.encode(), vec![0x00, 0x01, 0x01, 0x01]);
    }

    #[test]
    fn route_refresh_eorr_encodes_correctly() {
        let msg = RouteRefreshMessage::eorr();
        // AFI=1 (0x00 0x01), subtype=2 (0x02), SAFI=1 (0x01)
        assert_eq!(msg.encode(), vec![0x00, 0x01, 0x02, 0x01]);
    }

    #[test]
    fn route_refresh_decode_ipv4_unicast() {
        let decoded = RouteRefreshMessage::decode(&[0x00, 0x01, 0x00, 0x01]).unwrap();
        assert_eq!(decoded, RouteRefreshMessage::ipv4_unicast());
    }

    #[test]
    fn route_refresh_decode_truncated_returns_err() {
        let result = RouteRefreshMessage::decode(&[0x00, 0x01, 0x00]);
        assert!(result.is_err());
        assert!(matches!(result, Err(BgpMessageError::Truncated)));
    }

    #[test]
    fn bgp_route_refresh_encodes_with_type_5() {
        let msg = BgpMessage::RouteRefresh(RouteRefreshMessage::ipv4_unicast());
        let encoded = msg.encode();
        // BGP header is 19 bytes + 4 bytes payload
        assert_eq!(encoded.len(), BGP_HEADER_LEN + 4);
        assert_eq!(&encoded[..16], &BGP_MARKER);
        // type byte is at offset 18
        assert_eq!(encoded[18], 5, "RouteRefresh type byte must be 5");
        // payload at [19..23]
        assert_eq!(&encoded[BGP_HEADER_LEN..], &[0x00, 0x01, 0x00, 0x01]);
    }

    #[test]
    fn bgp_decode_type_5_produces_route_refresh_variant() {
        let payload = &[0x00u8, 0x01, 0x00, 0x01];
        let decoded = BgpMessage::decode(5, payload).unwrap();
        assert!(matches!(decoded, BgpMessage::RouteRefresh(_)));
        if let BgpMessage::RouteRefresh(rr) = decoded {
            assert_eq!(rr, RouteRefreshMessage::ipv4_unicast());
        }
    }

    // ── Existing tests ────────────────────────────────────────────────────────

    #[test]
    fn keepalive_encodes_to_19_bytes() {
        let encoded = BgpMessage::Keepalive.encode();
        assert_eq!(
            encoded.len(),
            19,
            "KEEPALIVE message must be exactly 19 bytes (header only)"
        );
    }

    #[test]
    fn open_roundtrip() {
        let bgp_id: Ipv4Addr = "10.0.0.2".parse().unwrap();
        let caps = vec![Capability::FourOctetAsn(65000), Capability::RouteRefresh];
        let original = OpenMessage::new(65000, 90, bgp_id, caps);
        let msg = BgpMessage::Open(original.clone());

        // Encode
        let encoded = msg.encode();
        assert!(encoded.len() >= BGP_HEADER_LEN);
        assert_eq!(&encoded[..16], &BGP_MARKER);

        // Decode
        let msg_type = encoded[18];
        let payload = &encoded[BGP_HEADER_LEN..];
        let decoded = BgpMessage::decode(msg_type, payload).expect("should decode");

        match decoded {
            BgpMessage::Open(open) => {
                assert_eq!(open.version, 4);
                assert_eq!(open.my_as, 65000);
                assert_eq!(open.hold_time, 90);
                assert_eq!(open.bgp_id, bgp_id);
                assert_eq!(open.capabilities, original.capabilities);
            }
            _ => panic!("expected Open message"),
        }
    }

    #[test]
    fn notification_roundtrip() {
        let original = NotificationMessage::hold_timer_expired();
        let msg = BgpMessage::Notification(original.clone());

        let encoded = msg.encode();
        let msg_type = encoded[18];
        let payload = &encoded[BGP_HEADER_LEN..];
        let decoded = BgpMessage::decode(msg_type, payload).expect("should decode");

        match decoded {
            BgpMessage::Notification(notif) => {
                assert_eq!(notif.error_code, 4);
                assert_eq!(notif.error_subcode, 0);
                assert!(notif.data.is_empty());
            }
            _ => panic!("expected Notification message"),
        }
    }

    #[test]
    fn as_trans_used_for_large_as() {
        let bgp_id: Ipv4Addr = "10.0.0.1".parse().unwrap();
        let open = OpenMessage::new(131072, 90, bgp_id, vec![]);
        assert_eq!(
            open.my_as, 23456,
            "local_as > 65535 should use AS_TRANS (23456) in my_as field"
        );
    }

    #[test]
    fn keepalive_header_is_correct() {
        let encoded = BgpMessage::Keepalive.encode();
        // Marker
        assert_eq!(&encoded[..16], &BGP_MARKER);
        // Length = 19
        let len = u16::from_be_bytes([encoded[16], encoded[17]]);
        assert_eq!(len, 19);
        // Type = 4 (KEEPALIVE per RFC 4271 §4.1)
        assert_eq!(encoded[18], 4);
    }

    // ── Hard Reset (RFC 8538) notification tests ──────────────────────────────

    #[test]
    fn test_notification_hard_reset() {
        // hard_reset() must create (error_code=6, error_subcode=6)
        let notif = NotificationMessage::hard_reset();
        assert_eq!(notif.error_code, 6);
        assert_eq!(notif.error_subcode, 6);
        assert!(
            notif.is_hard_reset(),
            "hard_reset() must be detected by is_hard_reset()"
        );

        // cease() (6, 4) must NOT be detected as hard reset
        let cease = NotificationMessage::cease();
        assert!(
            !cease.is_hard_reset(),
            "cease() (6,4) must not be detected as hard reset"
        );

        // hold_timer_expired (4, 0) must NOT be detected as hard reset
        let hold = NotificationMessage::hold_timer_expired();
        assert!(
            !hold.is_hard_reset(),
            "hold_timer_expired (4,0) must not be detected as hard reset"
        );

        // (2, 6) OPEN Error: Unacceptable Hold Time must NOT be detected as hard reset
        let open_err = NotificationMessage {
            error_code: 2,
            error_subcode: 6,
            data: vec![],
        };
        assert!(
            !open_err.is_hard_reset(),
            "(2,6) must not be detected as hard reset"
        );
    }

    #[test]
    fn notification_is_hard_reset_checks_both_code_and_subcode() {
        // Only (6, 6) is Hard Reset — not (6, anything_else) or (anything_else, 6)
        assert!(NotificationMessage {
            error_code: 6,
            error_subcode: 6,
            data: vec![]
        }
        .is_hard_reset());
        assert!(!NotificationMessage {
            error_code: 6,
            error_subcode: 5,
            data: vec![]
        }
        .is_hard_reset());
        assert!(!NotificationMessage {
            error_code: 5,
            error_subcode: 6,
            data: vec![]
        }
        .is_hard_reset());
    }

    // ── RFC 9003 Shutdown Communication tests ─────────────────────────────────

    #[test]
    fn test_shutdown_with_reason_encode_decode() {
        let msg = NotificationMessage::administrative_shutdown_with_reason("maintenance window");
        assert_eq!(msg.error_code, 6);
        assert_eq!(msg.error_subcode, 2);
        // data[0] = length byte = 18, followed by "maintenance window" bytes
        assert_eq!(msg.data[0], 18u8);
        assert_eq!(&msg.data[1..], b"maintenance window");
        assert_eq!(
            msg.shutdown_reason(),
            Some("maintenance window".to_string())
        );
    }

    #[test]
    fn test_administrative_reset_with_reason() {
        let msg = NotificationMessage::administrative_reset_with_reason("reconfig");
        assert_eq!(msg.error_code, 6);
        assert_eq!(msg.error_subcode, 4);
        assert_eq!(msg.shutdown_reason(), Some("reconfig".to_string()));
    }

    #[test]
    fn test_shutdown_reason_empty_data() {
        // cease() has error_subcode=4 but empty data — should return None
        let msg = NotificationMessage::cease();
        assert_eq!(msg.shutdown_reason(), None);
    }

    #[test]
    fn test_shutdown_reason_non_cease() {
        // hold_timer_expired (error_code=4) should return None
        let msg = NotificationMessage::hold_timer_expired();
        assert_eq!(msg.shutdown_reason(), None);
    }

    #[test]
    fn test_shutdown_reason_malformed() {
        // data claims reason_len=10 but only 1 byte present — return None
        let msg = NotificationMessage {
            error_code: 6,
            error_subcode: 2,
            data: vec![10],
        };
        assert_eq!(msg.shutdown_reason(), None);
    }

    #[test]
    fn test_shutdown_reason_truncation() {
        // 300-byte ASCII reason — must truncate to 255 bytes
        let long_reason = "x".repeat(300);
        let msg = NotificationMessage::administrative_shutdown_with_reason(&long_reason);
        assert_eq!(msg.data[0], 255u8);
        assert_eq!(msg.data.len(), 256); // 1 length byte + 255 data bytes
        assert_eq!(msg.shutdown_reason(), Some("x".repeat(255)));
    }

    #[test]
    fn test_shutdown_reason_utf8_truncation() {
        // Each '€' is 3 bytes. 85 × 3 = 255 exactly, 86 × 3 = 258 > 255.
        // So 300 bytes of '€' (100 chars) must truncate at char boundary to 255 bytes = 85 chars.
        let euro_reason = "€".repeat(100); // 100 × 3 = 300 bytes
        let msg = NotificationMessage::administrative_shutdown_with_reason(&euro_reason);
        let len = msg.data[0] as usize;
        // Must be a valid char boundary (multiple of 3)
        assert_eq!(len % 3, 0, "truncated length must be at char boundary");
        assert!(len <= 255, "truncated length must be <= 255");
        let decoded = msg.shutdown_reason().expect("must decode");
        assert!(decoded.is_ascii() || !decoded.is_empty());
        // Verify it's valid UTF-8 and chars match expected count
        let char_count = decoded.chars().count();
        assert_eq!(char_count, len / 3);
    }

    #[test]
    fn test_shutdown_reason_invalid_utf8() {
        // data with invalid UTF-8 after length byte — should return None
        let mut data = vec![3u8]; // claims 3 bytes
        data.extend_from_slice(&[0xFF, 0xFE, 0xFD]); // invalid UTF-8
        let msg = NotificationMessage {
            error_code: 6,
            error_subcode: 2,
            data,
        };
        assert_eq!(msg.shutdown_reason(), None);
    }

    // ── Role Mismatch NOTIFICATION tests (RFC 9234) ───────────────────────────

    #[test]
    fn role_mismatch_has_error_code_2_subcode_11() {
        let notif = NotificationMessage::role_mismatch();
        assert_eq!(
            notif.error_code, 2,
            "role_mismatch should have error_code=2 (OPEN Message Error)"
        );
        assert_eq!(
            notif.error_subcode, 11,
            "role_mismatch should have error_subcode=11 (Role Mismatch)"
        );
        assert!(
            notif.data.is_empty(),
            "role_mismatch should have empty data"
        );
    }

    #[test]
    fn role_mismatch_round_trips_through_encode_decode() {
        let notif = NotificationMessage::role_mismatch();
        let encoded = notif.encode();
        let decoded = NotificationMessage::decode(&encoded).expect("should decode role_mismatch");
        assert_eq!(decoded.error_code, 2);
        assert_eq!(decoded.error_subcode, 11);
        assert!(decoded.data.is_empty());
    }
}
