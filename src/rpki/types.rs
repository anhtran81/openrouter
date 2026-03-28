use crate::bgp::attributes::{AsPathSegment, PathAttribute};
use ipnetwork::{Ipv4Network, Ipv6Network};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};

/// RFC 6811 §2 — Route Origin Validation state.
/// Default is NotFound (no covering VRP found).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ValidationState {
    Valid,
    Invalid,
    #[default]
    NotFound,
}

impl ValidationState {
    /// Numeric preference for decision-process tiebreaker.
    /// Valid(2) > NotFound(1) > Invalid(0) — prefer more secure routes.
    pub(crate) fn preference(&self) -> u8 {
        match self {
            Self::Valid => 2,
            Self::NotFound => 1,
            Self::Invalid => 0,
        }
    }
}

impl fmt::Display for ValidationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Valid => write!(f, "valid"),
            Self::Invalid => write!(f, "invalid"),
            Self::NotFound => write!(f, "not-found"),
        }
    }
}

/// A single Validated ROA Payload entry.
/// Stored in VrpTable keyed by (network_addr, prefix_len).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VrpEntry {
    /// VRP prefix length (same as the HashMap key's u8).
    pub prefix_len: u8,
    /// Maximum route prefix length this VRP authorizes.
    pub max_length: u8,
    /// Origin ASN this VRP authorizes.
    pub origin_asn: u32,
}

/// In-memory VRP table using HashMap for O(32) per-route validation.
/// Keys: (truncated network address, prefix_len).
/// Value: all VRPs sharing that exact origin prefix.
#[derive(Debug, Clone)]
pub(crate) struct VrpTable {
    /// IPv4 VRPs: keyed by (masked network addr, prefix_len).
    pub v4: HashMap<(Ipv4Addr, u8), Vec<VrpEntry>>,
    /// IPv6 VRPs: keyed by (masked network addr, prefix_len).
    pub v6: HashMap<(Ipv6Addr, u8), Vec<VrpEntry>>,
    /// RTR serial number of the last successful End-of-Data.
    pub serial: u32,
    /// RTR session_id from the last Cache Response.
    pub session_id: u16,
    /// True when the table is from a previous connection (stale per RFC 8210 §6).
    pub stale: bool,
}

impl Default for VrpTable {
    fn default() -> Self {
        Self::new()
    }
}

impl VrpTable {
    pub(crate) fn new() -> Self {
        VrpTable {
            v4: HashMap::new(),
            v6: HashMap::new(),
            serial: 0,
            session_id: 0,
            stale: false,
        }
    }

    /// Insert an IPv4 VRP. The prefix addr is automatically masked to the prefix_len.
    pub(crate) fn insert_v4(
        &mut self,
        prefix: Ipv4Addr,
        prefix_len: u8,
        max_length: u8,
        origin_asn: u32,
    ) {
        let masked = mask_prefix_v4(prefix, prefix_len);
        let entry = VrpEntry {
            prefix_len,
            max_length,
            origin_asn,
        };
        self.v4.entry((masked, prefix_len)).or_default().push(entry);
    }

    /// Insert an IPv6 VRP. The prefix addr is automatically masked to the prefix_len.
    pub(crate) fn insert_v6(
        &mut self,
        prefix: Ipv6Addr,
        prefix_len: u8,
        max_length: u8,
        origin_asn: u32,
    ) {
        let masked = mask_prefix_v6(prefix, prefix_len);
        let entry = VrpEntry {
            prefix_len,
            max_length,
            origin_asn,
        };
        self.v6.entry((masked, prefix_len)).or_default().push(entry);
    }

    /// Remove an IPv4 VRP. No-op if not found.
    pub(crate) fn remove_v4(
        &mut self,
        prefix: Ipv4Addr,
        prefix_len: u8,
        max_length: u8,
        origin_asn: u32,
    ) {
        let masked = mask_prefix_v4(prefix, prefix_len);
        if let Some(entries) = self.v4.get_mut(&(masked, prefix_len)) {
            entries.retain(|e| !(e.max_length == max_length && e.origin_asn == origin_asn));
            if entries.is_empty() {
                self.v4.remove(&(masked, prefix_len));
            }
        }
    }

    /// Remove an IPv6 VRP. No-op if not found.
    pub(crate) fn remove_v6(
        &mut self,
        prefix: Ipv6Addr,
        prefix_len: u8,
        max_length: u8,
        origin_asn: u32,
    ) {
        let masked = mask_prefix_v6(prefix, prefix_len);
        if let Some(entries) = self.v6.get_mut(&(masked, prefix_len)) {
            entries.retain(|e| !(e.max_length == max_length && e.origin_asn == origin_asn));
            if entries.is_empty() {
                self.v6.remove(&(masked, prefix_len));
            }
        }
    }

    /// Remove all VRPs and reset serial/session_id.
    #[allow(dead_code)]
    pub(crate) fn clear(&mut self) {
        self.v4.clear();
        self.v6.clear();
        self.serial = 0;
        self.session_id = 0;
        self.stale = false;
    }

    /// Total number of VRP entries (sum of all Vec<VrpEntry> lengths).
    pub(crate) fn vrp_count(&self) -> usize {
        let v4: usize = self.v4.values().map(|v| v.len()).sum();
        let v6: usize = self.v6.values().map(|v| v.len()).sum();
        v4 + v6
    }
}

/// Per-peer RPKI policy controlling how Invalid routes are handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RpkiPolicy {
    /// prefer-valid: use validation state as decision-process tiebreaker only.
    PreferValid,
    /// reject-invalid: drop routes with Invalid state before Adj-RIB-In insertion.
    RejectInvalid,
}

/// Mask an IPv4 address to a given prefix length.
fn mask_prefix_v4(ip: Ipv4Addr, len: u8) -> Ipv4Addr {
    let mask = if len == 0 {
        0u32
    } else {
        u32::MAX << (32 - len)
    };
    Ipv4Addr::from(u32::from(ip) & mask)
}

/// Mask an IPv6 address to a given prefix length.
fn mask_prefix_v6(ip: Ipv6Addr, len: u8) -> Ipv6Addr {
    let mask = if len == 0 {
        0u128
    } else {
        u128::MAX << (128 - len)
    };
    Ipv6Addr::from(u128::from(ip) & mask)
}

/// RFC 6811 §2: validate an IPv4 route against the VRP table.
///
/// Algorithm: for each covering prefix length (0..=route_len), check if a VRP
/// exists. If any VRP matches (route_len <= max_length AND asn matches), return Valid.
/// If any covering VRP exists but none match, return Invalid.
/// Otherwise return NotFound.
pub(crate) fn validate_ipv4(
    table: &VrpTable,
    prefix: Ipv4Network,
    origin_asn: u32,
) -> ValidationState {
    let route_ip = prefix.network();
    let route_len = prefix.prefix();
    let mut any_covering = false;

    for len in 0u8..=route_len {
        let covering_net = mask_prefix_v4(route_ip, len);
        if let Some(vrps) = table.v4.get(&(covering_net, len)) {
            for vrp in vrps {
                any_covering = true;
                // RFC 6811 §2: match if route_len <= vrp.max_length AND asn matches
                if route_len <= vrp.max_length && origin_asn == vrp.origin_asn {
                    return ValidationState::Valid;
                }
            }
        }
    }

    if any_covering {
        ValidationState::Invalid
    } else {
        ValidationState::NotFound
    }
}

/// RFC 6811 §2: validate an IPv6 route against the VRP table.
///
/// Mirrors validate_ipv4 logic with u128 mask arithmetic.
pub(crate) fn validate_ipv6(
    table: &VrpTable,
    prefix: Ipv6Network,
    origin_asn: u32,
) -> ValidationState {
    let route_ip = prefix.network();
    let route_len = prefix.prefix();
    let mut any_covering = false;

    for len in 0u8..=route_len {
        let covering_net = mask_prefix_v6(route_ip, len);
        if let Some(vrps) = table.v6.get(&(covering_net, len)) {
            for vrp in vrps {
                any_covering = true;
                if route_len <= vrp.max_length && origin_asn == vrp.origin_asn {
                    return ValidationState::Valid;
                }
            }
        }
    }

    if any_covering {
        ValidationState::Invalid
    } else {
        ValidationState::NotFound
    }
}

/// RFC 6811 §2: extract the origin ASN from a BGP AS_PATH attribute list.
///
/// Returns the last ASN in the last AS_SEQUENCE segment.
/// This is the origin AS, distinct from the neighboring AS (first AS in first sequence).
/// Returns None for empty AS_PATH or AS_SET-only paths.
pub(crate) fn origin_as(attributes: &[PathAttribute]) -> Option<u32> {
    let mut last_sequence_asns: Option<&Vec<u32>> = None;
    for attr in attributes {
        if let PathAttribute::AsPath(path) = attr {
            for segment in &path.0 {
                if let AsPathSegment::Sequence(asns) = segment {
                    last_sequence_asns = Some(asns);
                }
            }
        }
    }
    last_sequence_asns?.last().copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bgp::attributes::{AsPath, AsPathSegment, PathAttribute};

    // ── ValidationState tests ────────────────────────────────────────────────

    #[test]
    fn validation_state_default_is_not_found() {
        assert_eq!(ValidationState::default(), ValidationState::NotFound);
    }

    #[test]
    fn validation_state_preference_values() {
        assert_eq!(ValidationState::Valid.preference(), 2);
        assert_eq!(ValidationState::NotFound.preference(), 1);
        assert_eq!(ValidationState::Invalid.preference(), 0);
    }

    #[test]
    fn validation_state_display() {
        assert_eq!(ValidationState::Valid.to_string(), "valid");
        assert_eq!(ValidationState::Invalid.to_string(), "invalid");
        assert_eq!(ValidationState::NotFound.to_string(), "not-found");
    }

    // ── RpkiPolicy serde tests ────────────────────────────────────────────────

    #[test]
    fn rpki_policy_serde_roundtrip_reject_invalid() {
        // Test using toml (available in Cargo.toml)
        #[derive(Serialize, Deserialize)]
        struct Wrapper {
            policy: RpkiPolicy,
        }
        let w = Wrapper {
            policy: RpkiPolicy::RejectInvalid,
        };
        let serialized = toml::to_string(&w).unwrap();
        assert!(
            serialized.contains("reject-invalid"),
            "serialized: {}",
            serialized
        );
        let parsed: Wrapper = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed.policy, RpkiPolicy::RejectInvalid);
    }

    #[test]
    fn rpki_policy_serde_roundtrip_prefer_valid() {
        #[derive(Serialize, Deserialize)]
        struct Wrapper {
            policy: RpkiPolicy,
        }
        let w = Wrapper {
            policy: RpkiPolicy::PreferValid,
        };
        let serialized = toml::to_string(&w).unwrap();
        assert!(
            serialized.contains("prefer-valid"),
            "serialized: {}",
            serialized
        );
        let parsed: Wrapper = toml::from_str(&serialized).unwrap();
        assert_eq!(parsed.policy, RpkiPolicy::PreferValid);
    }

    // ── VrpTable insert / clear tests ─────────────────────────────────────────

    #[test]
    fn vrp_table_insert_v4_and_count() {
        let mut table = VrpTable::new();
        assert_eq!(table.vrp_count(), 0);
        table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        assert_eq!(table.vrp_count(), 1);
        table.insert_v4(Ipv4Addr::new(10, 0, 0, 0), 8, 16, 65002);
        assert_eq!(table.vrp_count(), 2);
    }

    #[test]
    fn vrp_table_clear_resets_everything() {
        let mut table = VrpTable::new();
        table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        table.serial = 42;
        table.session_id = 7;
        table.stale = true;
        table.clear();
        assert_eq!(table.vrp_count(), 0);
        assert_eq!(table.serial, 0);
        assert_eq!(table.session_id, 0);
        assert!(!table.stale);
    }

    // ── validate_ipv4 tests ───────────────────────────────────────────────────

    #[test]
    fn validate_ipv4_not_found_when_no_vrp_covers_prefix() {
        let table = VrpTable::new();
        let prefix = Ipv4Network::new(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap();
        assert_eq!(
            validate_ipv4(&table, prefix, 65001),
            ValidationState::NotFound
        );
    }

    #[test]
    fn validate_ipv4_valid_when_vrp_covers_and_asn_matches() {
        let mut table = VrpTable::new();
        // VRP: 192.168.1.0/24, max_length=24, ASN=65001
        table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        let prefix = Ipv4Network::new(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap();
        assert_eq!(validate_ipv4(&table, prefix, 65001), ValidationState::Valid);
    }

    #[test]
    fn validate_ipv4_invalid_when_vrp_covers_but_asn_does_not_match() {
        let mut table = VrpTable::new();
        table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        let prefix = Ipv4Network::new(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap();
        assert_eq!(
            validate_ipv4(&table, prefix, 65002),
            ValidationState::Invalid
        );
    }

    #[test]
    fn validate_ipv4_covering_vrp_at_slash16_validates_slash24_with_max_length_24() {
        let mut table = VrpTable::new();
        // VRP: 192.168.0.0/16, max_length=24, ASN=65001
        // Route: 192.168.1.0/24 → should be Valid (route_len=24 <= max_length=24, same ASN)
        table.insert_v4(Ipv4Addr::new(192, 168, 0, 0), 16, 24, 65001);
        let prefix = Ipv4Network::new(Ipv4Addr::new(192, 168, 1, 0), 24).unwrap();
        assert_eq!(validate_ipv4(&table, prefix, 65001), ValidationState::Valid);
    }

    #[test]
    fn validate_ipv4_invalid_when_route_exceeds_vrp_max_length() {
        let mut table = VrpTable::new();
        // VRP: 192.168.1.0/24, max_length=24, ASN=65001
        // Route: 192.168.1.0/25 → route_len=25 > max_length=24 → Invalid
        table.insert_v4(Ipv4Addr::new(192, 168, 1, 0), 24, 24, 65001);
        let prefix = Ipv4Network::new(Ipv4Addr::new(192, 168, 1, 0), 25).unwrap();
        assert_eq!(
            validate_ipv4(&table, prefix, 65001),
            ValidationState::Invalid
        );
    }

    // ── validate_ipv6 tests ───────────────────────────────────────────────────

    #[test]
    fn validate_ipv6_not_found_when_no_vrp() {
        let table = VrpTable::new();
        let prefix = Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap();
        assert_eq!(
            validate_ipv6(&table, prefix, 65001),
            ValidationState::NotFound
        );
    }

    #[test]
    fn validate_ipv6_valid_when_vrp_covers_and_asn_matches() {
        let mut table = VrpTable::new();
        table.insert_v6(
            Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0),
            32,
            48,
            65001,
        );
        let prefix = Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap();
        assert_eq!(validate_ipv6(&table, prefix, 65001), ValidationState::Valid);
    }

    #[test]
    fn validate_ipv6_invalid_when_asn_mismatch() {
        let mut table = VrpTable::new();
        table.insert_v6(
            Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0),
            32,
            48,
            65001,
        );
        let prefix = Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32).unwrap();
        assert_eq!(
            validate_ipv6(&table, prefix, 65002),
            ValidationState::Invalid
        );
    }

    #[test]
    fn validate_ipv6_covering_prefix_valid() {
        let mut table = VrpTable::new();
        // VRP at /32, max_length=48, route at /48 should be Valid
        table.insert_v6(
            Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0),
            32,
            48,
            65001,
        );
        let prefix =
            Ipv6Network::new(Ipv6Addr::new(0x2001, 0xdb8, 0x1, 0, 0, 0, 0, 0), 48).unwrap();
        assert_eq!(validate_ipv6(&table, prefix, 65001), ValidationState::Valid);
    }

    // ── origin_as tests ───────────────────────────────────────────────────────

    #[test]
    fn origin_as_returns_last_asn_in_last_sequence() {
        // AS_PATH: [65001, 65002, 65003] — origin is 65003
        let attrs = vec![PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![65001, 65002, 65003]),
        ]))];
        assert_eq!(origin_as(&attrs), Some(65003));
    }

    #[test]
    fn origin_as_returns_last_sequence_segment() {
        // AS_PATH: Sequence[65001, 65002], Sequence[65010, 65020]
        // Last sequence is [65010, 65020], last AS is 65020
        let attrs = vec![PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![65001, 65002]),
            AsPathSegment::Sequence(vec![65010, 65020]),
        ]))];
        assert_eq!(origin_as(&attrs), Some(65020));
    }

    #[test]
    fn origin_as_returns_none_for_empty_as_path() {
        let attrs = vec![PathAttribute::AsPath(AsPath(vec![]))];
        assert_eq!(origin_as(&attrs), None);
    }

    #[test]
    fn origin_as_returns_none_for_set_only_path() {
        let attrs = vec![PathAttribute::AsPath(AsPath(vec![AsPathSegment::Set(
            vec![65001, 65002],
        )]))];
        assert_eq!(origin_as(&attrs), None);
    }

    #[test]
    fn origin_as_returns_none_for_no_as_path_attribute() {
        let attrs: Vec<PathAttribute> = vec![];
        assert_eq!(origin_as(&attrs), None);
    }

    #[test]
    fn origin_as_ignores_set_finds_last_sequence() {
        // Sequence[65001], Set[65005, 65006], Sequence[65010]
        // last sequence is [65010], origin = 65010
        let attrs = vec![PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(vec![65001]),
            AsPathSegment::Set(vec![65005, 65006]),
            AsPathSegment::Sequence(vec![65010]),
        ]))];
        assert_eq!(origin_as(&attrs), Some(65010));
    }
}
