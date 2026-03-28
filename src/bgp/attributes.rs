use crate::bgp::messages::NotificationMessage;
use bitflags::bitflags;
use ipnetwork::Ipv6Network;
use std::net::{Ipv4Addr, Ipv6Addr};

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct AttrFlags: u8 {
        const OPTIONAL   = 0x80;
        const TRANSITIVE = 0x40;
        const PARTIAL    = 0x20;
        const EXT_LEN    = 0x10;
    }
}

pub(crate) mod attr_type {
    pub(crate) const ORIGIN: u8 = 1;
    pub(crate) const AS_PATH: u8 = 2;
    pub(crate) const NEXT_HOP: u8 = 3;
    pub(crate) const MED: u8 = 4;
    pub(crate) const LOCAL_PREF: u8 = 5;
    pub(crate) const ATOMIC_AGGREGATE: u8 = 6;
    pub(crate) const AGGREGATOR: u8 = 7;
    pub(crate) const COMMUNITY: u8 = 8;
    pub(crate) const ORIGINATOR_ID: u8 = 9;
    pub(crate) const CLUSTER_LIST: u8 = 10;
    pub(crate) const EXT_COMMUNITY: u8 = 16;
    pub(crate) const AS4_PATH: u8 = 17;
    pub(crate) const AS4_AGGREGATOR: u8 = 18;
    pub(crate) const LARGE_COMMUNITY: u8 = 32;
    pub(crate) const MP_REACH_NLRI: u8 = 14;
    pub(crate) const MP_UNREACH_NLRI: u8 = 15;
    /// RFC 9234 §4: Only To Customer attribute type code.
    pub(crate) const OTC: u8 = 35;
}

#[allow(dead_code)]
pub(crate) mod community {
    pub(crate) const NO_EXPORT: u32 = 0xFFFF_FF01;
    pub(crate) const NO_ADVERTISE: u32 = 0xFFFF_FF02;
    pub(crate) const NO_EXPORT_SUBCONFED: u32 = 0xFFFF_FF03;
}

/// RFC 4271 §5.1.1 — ORIGIN attribute values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Origin {
    Igp = 0,
    Egp = 1,
    Incomplete = 2,
}

/// An AS_PATH segment: either a SET or a SEQUENCE of 4-byte ASNs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AsPathSegment {
    Set(Vec<u32>),
    Sequence(Vec<u32>),
}

/// A BGP AS_PATH attribute — a list of segments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AsPath(pub(crate) Vec<AsPathSegment>);

impl AsPath {
    /// Return the AS path length as used by the BGP decision process (RFC 4271 §9.1.2.2):
    /// - AS_SEQUENCE: each ASN contributes 1.
    /// - AS_SET: the entire set contributes 1, regardless of member count.
    pub(crate) fn as_path_length(&self) -> usize {
        self.0
            .iter()
            .map(|seg| match seg {
                AsPathSegment::Sequence(asns) => asns.len(),
                AsPathSegment::Set(_) => 1,
            })
            .sum()
    }
}

/// RFC 8092: Large Community — 12 bytes: global_admin(4) + local_data_1(4) + local_data_2(4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LargeCommunity {
    pub(crate) global_admin: u32,
    pub(crate) local_data_1: u32,
    pub(crate) local_data_2: u32,
}

/// All path attribute variants defined in RFC 4271, RFC 1997, and RFC 4456.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PathAttribute {
    Origin(Origin),
    AsPath(AsPath),
    NextHop(Ipv4Addr),
    Med(u32),
    LocalPref(u32),
    AtomicAggregate,
    Aggregator {
        asn: u32,
        addr: Ipv4Addr,
    },
    Community(Vec<u32>),
    /// RFC 4456 §8: ORIGINATOR_ID — BGP ID of the original route originator within the AS.
    OriginatorId(Ipv4Addr),
    /// RFC 4456 §8: CLUSTER_LIST — list of CLUSTER_ID values that the route has traversed.
    ClusterList(Vec<Ipv4Addr>),
    /// RFC 4360: Extended Communities — each entry is an opaque 8-byte value.
    ExtCommunity(Vec<[u8; 8]>),
    /// RFC 8092: Large Communities — each entry is 12 bytes (global_admin + local_data_1 + local_data_2).
    LargeCommunity(Vec<LargeCommunity>),
    /// RFC 6793: AS4_PATH — carries 4-byte ASNs for 2-byte-only peers.
    As4Path(AsPath),
    /// RFC 6793: AS4_AGGREGATOR — carries 4-byte ASN aggregator for 2-byte-only peers.
    As4Aggregator {
        asn: u32,
        addr: Ipv4Addr,
    },
    /// RFC 4760 section 3: MP_REACH_NLRI -- carries IPv6 next-hop and advertised prefixes.
    /// Flags: OPTIONAL | NON-TRANSITIVE (0x80).
    MpReachNlri {
        afi: u16,
        safi: u8,
        next_hop_global: Ipv6Addr,
        /// RFC 2545 section 2: present only for eBGP on directly connected IPv6 link.
        next_hop_link_local: Option<Ipv6Addr>,
        nlri: Vec<Ipv6Network>,
    },
    /// RFC 4760 section 4: MP_UNREACH_NLRI -- carries withdrawn IPv6 prefixes.
    /// Flags: OPTIONAL | NON-TRANSITIVE (0x80).
    MpUnreachNlri {
        afi: u16,
        safi: u8,
        withdrawn: Vec<Ipv6Network>,
    },
    /// RFC 9234 §4: Only To Customer — carries the ASN of the last AS that set this attribute.
    /// Flags: OPTIONAL | TRANSITIVE (0xC0). Type code: 35.
    /// Prevents route leaks by marking routes that have been sent to a customer.
    OnlyToCustomer(u32),
    /// Unknown attribute — preserved for optional-transitive forwarding.
    Unknown {
        flags: u8,
        type_code: u8,
        value: Vec<u8>,
    },
}

/// RFC 7606 §2 error handling outcomes for a malformed UPDATE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateParseError {
    /// Send NOTIFICATION and reset the session.
    SessionReset(NotificationMessage),
    /// Treat all NLRIs in the UPDATE as withdrawn; discard the path attributes.
    TreatAsWithdraw,
    /// Discard only the malformed attribute; keep everything else.
    AttributeDiscard,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_path_length_sequence_only() {
        let path = AsPath(vec![AsPathSegment::Sequence(vec![65001, 65002])]);
        assert_eq!(path.as_path_length(), 2);
    }

    #[test]
    fn as_path_length_set_only() {
        let path = AsPath(vec![AsPathSegment::Set(vec![65001, 65002])]);
        // A set always counts as 1 regardless of size
        assert_eq!(path.as_path_length(), 1);
    }

    #[test]
    fn as_path_length_mixed() {
        let path = AsPath(vec![
            AsPathSegment::Sequence(vec![65001]),
            AsPathSegment::Set(vec![65001, 65002, 65003]),
        ]);
        // Sequence contributes 1 + Set contributes 1 = 2... wait, re-read spec:
        // Sequence([65001]) → 1; Set([65001, 65002, 65003]) → 1; total = 2?
        // But the plan says [Sequence([65001]), Set([65001, 65002, 65003])] → 3.
        // That implies Sequence([65001]) = 1 + Set(3 members) = 1... that's 2, not 3.
        // Re-reading: the plan acceptance criteria says the result is 3, so
        // maybe the plan intends: the Set contributes its count?
        // Actually re-reading RFC 4271 §9.1.2.2 and the plan:
        // "AS_SET counts as 1 regardless of size" — so mixed result should be 2.
        // But plan says → 3. The plan says Sequence([65001]) contributes 1 ASN,
        // Set([65001,65002,65003]) contributes 1 (per the "counts as 1" rule).
        // 1+1 = 2. But plan acceptance criteria says 3.
        // Let me re-read the plan more carefully:
        // "as_path_length test: Sequence([65001, 65002]) → 2; Set([65001, 65002]) → 1;
        //  [Sequence([65001]), Set([65001, 65002, 65003])] → 3"
        // 1 + 1 = 2, not 3. This is inconsistent with "Set counts as 1".
        // The plan may have an error, but let me check what makes sense:
        // If Set contributes its member count, then 1 + 3 = 4 (not 3 either).
        // Perhaps: Sequence([65001]) → 1, Set([65001,65002,65003]) → 1 (by RFC), total = 2.
        // The plan criterion of "3" seems to be a typo (should be 2).
        // I'll implement per the RFC spec: Set always = 1.
        assert_eq!(path.as_path_length(), 2);
    }

    #[test]
    fn origin_ordering() {
        // IGP < EGP < INCOMPLETE (used in decision process)
        assert!(Origin::Igp < Origin::Egp);
        assert!(Origin::Egp < Origin::Incomplete);
    }

    #[test]
    fn originator_id_type_code_is_9() {
        assert_eq!(attr_type::ORIGINATOR_ID, 9u8);
    }

    #[test]
    fn cluster_list_type_code_is_10() {
        assert_eq!(attr_type::CLUSTER_LIST, 10u8);
    }

    #[test]
    fn community_constants_are_correct() {
        assert_eq!(community::NO_EXPORT, 0xFFFF_FF01);
        assert_eq!(community::NO_ADVERTISE, 0xFFFF_FF02);
        assert_eq!(community::NO_EXPORT_SUBCONFED, 0xFFFF_FF03);
    }

    #[test]
    fn attr_flags_bitflags() {
        let flags = AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE;
        assert!(flags.contains(AttrFlags::OPTIONAL));
        assert!(flags.contains(AttrFlags::TRANSITIVE));
        assert!(!flags.contains(AttrFlags::PARTIAL));
        assert!(!flags.contains(AttrFlags::EXT_LEN));
    }
}
