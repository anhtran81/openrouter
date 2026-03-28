use crate::bgp::attributes::{
    attr_type, AsPath, AsPathSegment, AttrFlags, LargeCommunity, Origin, PathAttribute,
    UpdateParseError,
};
use crate::bgp::messages::NotificationMessage;
use ipnetwork::{Ipv4Network, Ipv6Network};
use std::net::{Ipv4Addr, Ipv6Addr};

/// The result of parsing a BGP UPDATE message body.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ParsedUpdate {
    /// Withdrawn prefixes (may be empty).
    pub(crate) withdrawn: Vec<Ipv4Network>,
    /// Path attributes (may be empty if only withdrawals).
    pub(crate) attributes: Vec<PathAttribute>,
    /// Advertised NLRI prefixes (may be empty if only withdrawals).
    pub(crate) nlri: Vec<Ipv4Network>,
    /// RFC 7911: NLRI with path IDs from Add-Path peers (empty for non-Add-Path).
    pub(crate) nlri_add_path: Vec<(u32, Ipv4Network)>,
    /// RFC 7911: Withdrawn NLRI with path IDs from Add-Path peers.
    pub(crate) withdrawn_add_path: Vec<(u32, Ipv4Network)>,
}

// ─── Segment type codes (RFC 4271 §4.3) ────────────────────────────────────
const AS_SET: u8 = 1;
const AS_SEQUENCE: u8 = 2;

// ─── RFC 4271 §6.3 UPDATE error subcodes ───────────────────────────────────
const ERR_CODE_UPDATE: u8 = 3;
const ERR_SUBCODE_BAD_ORIGIN: u8 = 6;
const ERR_SUBCODE_BAD_ASPATH: u8 = 11;

// ───────────────────────────────────────────────────────────────────────────
// NLRI / Withdrawn parsing helpers
// ───────────────────────────────────────────────────────────────────────────

/// Parse a sequence of variable-length NLRI prefixes from `data`.
///
/// Returns `Err(TreatAsWithdraw)` on any malformation (truncated, prefix_len > 32).
fn parse_nlri_list(data: &[u8]) -> Result<Vec<Ipv4Network>, UpdateParseError> {
    let mut prefixes = Vec::new();
    let mut cursor = 0;
    while cursor < data.len() {
        let prefix_len = match data.get(cursor) {
            Some(&v) => v,
            None => return Err(UpdateParseError::TreatAsWithdraw),
        };
        cursor += 1;
        if prefix_len > 32 {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let octets = (prefix_len as usize).div_ceil(8);
        if cursor + octets > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let mut addr_bytes = [0u8; 4];
        addr_bytes[..octets].copy_from_slice(&data[cursor..cursor + octets]);
        cursor += octets;
        let addr = Ipv4Addr::from(addr_bytes);
        // unwrap-free: prefix_len is 0..=32, which is always valid for Ipv4Network
        let net =
            Ipv4Network::new(addr, prefix_len).map_err(|_| UpdateParseError::TreatAsWithdraw)?;
        prefixes.push(net);
    }
    Ok(prefixes)
}

/// Parse a sequence of variable-length IPv6 NLRI prefixes from `data`.
///
/// Returns `Err(TreatAsWithdraw)` on any malformation (truncated, prefix_len > 128).
fn parse_nlri_list_v6(data: &[u8]) -> Result<Vec<Ipv6Network>, UpdateParseError> {
    let mut prefixes = Vec::new();
    let mut cursor = 0;
    while cursor < data.len() {
        let prefix_len = data[cursor];
        cursor += 1;
        if prefix_len > 128 {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let octets = (prefix_len as usize).div_ceil(8);
        if cursor + octets > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let mut addr_bytes = [0u8; 16];
        addr_bytes[..octets].copy_from_slice(&data[cursor..cursor + octets]);
        cursor += octets;
        let addr = Ipv6Addr::from(addr_bytes);
        let net =
            Ipv6Network::new(addr, prefix_len).map_err(|_| UpdateParseError::TreatAsWithdraw)?;
        prefixes.push(net);
    }
    Ok(prefixes)
}

/// RFC 7911: Parse a sequence of NLRI prefixes with 4-byte path IDs from `data`.
///
/// Wire format per entry: path_id(4 BE) + prefix_len(1) + addr_bytes(ceil(prefix_len/8)).
/// Returns `Err(TreatAsWithdraw)` on truncation or prefix_len > 32.
pub(crate) fn parse_nlri_list_with_path_id(
    data: &[u8],
) -> Result<Vec<(u32, Ipv4Network)>, UpdateParseError> {
    let mut prefixes = Vec::new();
    let mut cursor = 0;
    while cursor < data.len() {
        // Need at least 5 bytes: 4 for path_id + 1 for prefix_len
        if cursor + 5 > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let path_id = u32::from_be_bytes([
            data[cursor],
            data[cursor + 1],
            data[cursor + 2],
            data[cursor + 3],
        ]);
        cursor += 4;
        let prefix_len = data[cursor];
        cursor += 1;
        if prefix_len > 32 {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let octets = (prefix_len as usize).div_ceil(8);
        if cursor + octets > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let mut addr_bytes = [0u8; 4];
        addr_bytes[..octets].copy_from_slice(&data[cursor..cursor + octets]);
        cursor += octets;
        let addr = Ipv4Addr::from(addr_bytes);
        let net =
            Ipv4Network::new(addr, prefix_len).map_err(|_| UpdateParseError::TreatAsWithdraw)?;
        prefixes.push((path_id, net));
    }
    Ok(prefixes)
}

/// RFC 7911: Parse a sequence of IPv6 NLRI prefixes with 4-byte path IDs from `data`.
///
/// Wire format per entry: path_id(4 BE) + prefix_len(1) + addr_bytes(ceil(prefix_len/8)).
/// Returns `Err(TreatAsWithdraw)` on truncation or prefix_len > 128.
#[allow(dead_code)]
pub(crate) fn parse_nlri_list_v6_with_path_id(
    data: &[u8],
) -> Result<Vec<(u32, Ipv6Network)>, UpdateParseError> {
    let mut prefixes = Vec::new();
    let mut cursor = 0;
    while cursor < data.len() {
        // Need at least 5 bytes: 4 for path_id + 1 for prefix_len
        if cursor + 5 > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let path_id = u32::from_be_bytes([
            data[cursor],
            data[cursor + 1],
            data[cursor + 2],
            data[cursor + 3],
        ]);
        cursor += 4;
        let prefix_len = data[cursor];
        cursor += 1;
        if prefix_len > 128 {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let octets = (prefix_len as usize).div_ceil(8);
        if cursor + octets > data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let mut addr_bytes = [0u8; 16];
        addr_bytes[..octets].copy_from_slice(&data[cursor..cursor + octets]);
        cursor += octets;
        let addr = Ipv6Addr::from(addr_bytes);
        let net =
            Ipv6Network::new(addr, prefix_len).map_err(|_| UpdateParseError::TreatAsWithdraw)?;
        prefixes.push((path_id, net));
    }
    Ok(prefixes)
}

// ───────────────────────────────────────────────────────────────────────────
// Attribute value parsers
// ───────────────────────────────────────────────────────────────────────────

fn parse_origin(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() != 1 {
        return Err(UpdateParseError::SessionReset(NotificationMessage {
            error_code: ERR_CODE_UPDATE,
            error_subcode: ERR_SUBCODE_BAD_ORIGIN,
            data: vec![],
        }));
    }
    let origin = match value[0] {
        0 => Origin::Igp,
        1 => Origin::Egp,
        2 => Origin::Incomplete,
        _ => {
            return Err(UpdateParseError::SessionReset(NotificationMessage {
                error_code: ERR_CODE_UPDATE,
                error_subcode: ERR_SUBCODE_BAD_ORIGIN,
                data: vec![],
            }))
        }
    };
    Ok(PathAttribute::Origin(origin))
}

fn parse_as_path(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    let mut segments = Vec::new();
    let mut cursor = 0;

    while cursor < value.len() {
        let seg_type = match value.get(cursor) {
            Some(&v) => v,
            None => {
                return Err(UpdateParseError::SessionReset(NotificationMessage {
                    error_code: ERR_CODE_UPDATE,
                    error_subcode: ERR_SUBCODE_BAD_ASPATH,
                    data: vec![],
                }))
            }
        };
        cursor += 1;

        let seg_count = match value.get(cursor) {
            Some(&v) => v as usize,
            None => {
                return Err(UpdateParseError::SessionReset(NotificationMessage {
                    error_code: ERR_CODE_UPDATE,
                    error_subcode: ERR_SUBCODE_BAD_ASPATH,
                    data: vec![],
                }))
            }
        };
        cursor += 1;

        let bytes_needed = seg_count * 4;
        if cursor + bytes_needed > value.len() {
            return Err(UpdateParseError::SessionReset(NotificationMessage {
                error_code: ERR_CODE_UPDATE,
                error_subcode: ERR_SUBCODE_BAD_ASPATH,
                data: vec![],
            }));
        }

        let mut asns = Vec::with_capacity(seg_count);
        for _ in 0..seg_count {
            let bytes: [u8; 4] = match value[cursor..cursor + 4].try_into() {
                Ok(b) => b,
                Err(_) => {
                    return Err(UpdateParseError::SessionReset(NotificationMessage {
                        error_code: ERR_CODE_UPDATE,
                        error_subcode: ERR_SUBCODE_BAD_ASPATH,
                        data: vec![],
                    }))
                }
            };
            asns.push(u32::from_be_bytes(bytes));
            cursor += 4;
        }

        let segment = match seg_type {
            AS_SET => AsPathSegment::Set(asns),
            AS_SEQUENCE => AsPathSegment::Sequence(asns),
            _ => {
                return Err(UpdateParseError::SessionReset(NotificationMessage {
                    error_code: ERR_CODE_UPDATE,
                    error_subcode: ERR_SUBCODE_BAD_ASPATH,
                    data: vec![],
                }))
            }
        };
        segments.push(segment);
    }

    Ok(PathAttribute::AsPath(AsPath(segments)))
}

fn parse_next_hop(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() != 4 {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let bytes: [u8; 4] = value[..4]
        .try_into()
        .map_err(|_| UpdateParseError::TreatAsWithdraw)?;
    Ok(PathAttribute::NextHop(Ipv4Addr::from(bytes)))
}

fn parse_med(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() != 4 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let bytes: [u8; 4] = value[..4]
        .try_into()
        .map_err(|_| UpdateParseError::AttributeDiscard)?;
    Ok(PathAttribute::Med(u32::from_be_bytes(bytes)))
}

fn parse_local_pref(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() != 4 {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let bytes: [u8; 4] = value[..4]
        .try_into()
        .map_err(|_| UpdateParseError::TreatAsWithdraw)?;
    Ok(PathAttribute::LocalPref(u32::from_be_bytes(bytes)))
}

fn parse_atomic_aggregate(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if !value.is_empty() {
        return Err(UpdateParseError::AttributeDiscard);
    }
    Ok(PathAttribute::AtomicAggregate)
}

fn parse_aggregator(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    // 4-byte ASN + 4-byte IPv4 = 8 bytes
    if value.len() != 8 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let asn_bytes: [u8; 4] = value[..4]
        .try_into()
        .map_err(|_| UpdateParseError::AttributeDiscard)?;
    let addr_bytes: [u8; 4] = value[4..8]
        .try_into()
        .map_err(|_| UpdateParseError::AttributeDiscard)?;
    Ok(PathAttribute::Aggregator {
        asn: u32::from_be_bytes(asn_bytes),
        addr: Ipv4Addr::from(addr_bytes),
    })
}

fn parse_community(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if !value.len().is_multiple_of(4) {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let mut communities = Vec::with_capacity(value.len() / 4);
    let mut cursor = 0;
    while cursor + 4 <= value.len() {
        let bytes: [u8; 4] = value[cursor..cursor + 4]
            .try_into()
            .map_err(|_| UpdateParseError::AttributeDiscard)?;
        communities.push(u32::from_be_bytes(bytes));
        cursor += 4;
    }
    Ok(PathAttribute::Community(communities))
}

fn parse_ext_community(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if !value.len().is_multiple_of(8) {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let communities: Vec<[u8; 8]> = value
        .chunks(8)
        .map(|c| c.try_into().expect("chunk is exactly 8"))
        .collect();
    Ok(PathAttribute::ExtCommunity(communities))
}

fn parse_as4_path(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    // AS4_PATH has the same wire format as AS_PATH (segments of 4-byte ASNs)
    match parse_as_path(value)? {
        PathAttribute::AsPath(path) => Ok(PathAttribute::As4Path(path)),
        _ => unreachable!(),
    }
}

fn parse_as4_aggregator(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if value.len() != 8 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let asn = u32::from_be_bytes(value[0..4].try_into().unwrap());
    let addr = Ipv4Addr::new(value[4], value[5], value[6], value[7]);
    Ok(PathAttribute::As4Aggregator { asn, addr })
}

fn parse_large_community(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    if !value.len().is_multiple_of(12) {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let communities = value
        .chunks(12)
        .map(|c| LargeCommunity {
            global_admin: u32::from_be_bytes(c[0..4].try_into().unwrap()),
            local_data_1: u32::from_be_bytes(c[4..8].try_into().unwrap()),
            local_data_2: u32::from_be_bytes(c[8..12].try_into().unwrap()),
        })
        .collect();
    Ok(PathAttribute::LargeCommunity(communities))
}

fn parse_mp_reach_nlri(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    // Minimum: AFI(2) + SAFI(1) + nhlen(1) + SNPA(1) = 5 bytes
    if value.len() < 5 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let afi = u16::from_be_bytes([value[0], value[1]]);
    let safi = value[2];
    let nh_len = value[3] as usize;
    if value.len() < 4 + nh_len + 1 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let nh_bytes = &value[4..4 + nh_len];

    let (next_hop_global, next_hop_link_local) = match nh_len {
        16 => {
            let bytes: [u8; 16] = nh_bytes
                .try_into()
                .map_err(|_| UpdateParseError::AttributeDiscard)?;
            (Ipv6Addr::from(bytes), None)
        }
        32 => {
            let global_bytes: [u8; 16] = nh_bytes[..16]
                .try_into()
                .map_err(|_| UpdateParseError::AttributeDiscard)?;
            let ll_bytes: [u8; 16] = nh_bytes[16..]
                .try_into()
                .map_err(|_| UpdateParseError::AttributeDiscard)?;
            let global = Ipv6Addr::from(global_bytes);
            let ll = Ipv6Addr::from(ll_bytes);
            if global == Ipv6Addr::UNSPECIFIED {
                // FRR/BIRD pattern: :: / fe80::X — normalize to global=fe80::X, no link-local
                (ll, None)
            } else {
                (global, Some(ll))
            }
        }
        _ => return Err(UpdateParseError::AttributeDiscard),
    };

    let snpa_offset = 4 + nh_len;
    let nlri_start = snpa_offset + 1; // skip SNPA count byte
    let nlri = if nlri_start < value.len() {
        parse_nlri_list_v6(&value[nlri_start..])?
    } else {
        Vec::new()
    };

    Ok(PathAttribute::MpReachNlri {
        afi,
        safi,
        next_hop_global,
        next_hop_link_local,
        nlri,
    })
}

fn parse_mp_unreach_nlri(value: &[u8]) -> Result<PathAttribute, UpdateParseError> {
    // Minimum: AFI(2) + SAFI(1) = 3 bytes
    if value.len() < 3 {
        return Err(UpdateParseError::AttributeDiscard);
    }
    let afi = u16::from_be_bytes([value[0], value[1]]);
    let safi = value[2];
    let withdrawn = if value.len() > 3 {
        parse_nlri_list_v6(&value[3..])?
    } else {
        Vec::new()
    };
    Ok(PathAttribute::MpUnreachNlri {
        afi,
        safi,
        withdrawn,
    })
}

// ───────────────────────────────────────────────────────────────────────────
// Public API
// ───────────────────────────────────────────────────────────────────────────

/// Parse a BGP UPDATE message body (the payload after the 19-byte BGP header).
///
/// `peer_is_ibgp` indicates whether the sending peer is iBGP (affects LOCAL_PREF handling
/// in the decision process, but not parsing — kept for future use).
///
/// Returns `Ok(ParsedUpdate)` on success, or an RFC 7606 error variant on malformation.
pub(crate) fn parse_update(
    payload: &[u8],
    _peer_is_ibgp: bool,
) -> Result<ParsedUpdate, UpdateParseError> {
    // ── 1. Withdrawn Routes ───────────────────────────────────────────────
    if payload.len() < 2 {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let withdrawn_len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    let cursor_after_wlen = 2;
    if payload.len() < cursor_after_wlen + withdrawn_len {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let withdrawn_data = &payload[cursor_after_wlen..cursor_after_wlen + withdrawn_len];
    let withdrawn = parse_nlri_list(withdrawn_data)?;
    let mut cursor = cursor_after_wlen + withdrawn_len;

    // ── 2. Total Path Attribute Length ───────────────────────────────────
    if payload.len() < cursor + 2 {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let attr_total_len = u16::from_be_bytes([payload[cursor], payload[cursor + 1]]) as usize;
    cursor += 2;
    if payload.len() < cursor + attr_total_len {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let attr_data = &payload[cursor..cursor + attr_total_len];
    cursor += attr_total_len;

    // ── 3. Parse Path Attributes TLV loop ────────────────────────────────
    let mut attributes = Vec::new();
    let mut attr_cursor = 0;

    while attr_cursor < attr_data.len() {
        // Need at least 2 bytes: flags + type_code
        if attr_cursor + 2 > attr_data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let flags_byte = attr_data[attr_cursor];
        let type_code = attr_data[attr_cursor + 1];
        attr_cursor += 2;

        let flags = AttrFlags::from_bits_truncate(flags_byte);

        // Length: 1 or 2 bytes depending on EXT_LEN flag
        let attr_len: usize = if flags.contains(AttrFlags::EXT_LEN) {
            if attr_cursor + 2 > attr_data.len() {
                return Err(UpdateParseError::TreatAsWithdraw);
            }
            let len =
                u16::from_be_bytes([attr_data[attr_cursor], attr_data[attr_cursor + 1]]) as usize;
            attr_cursor += 2;
            len
        } else {
            if attr_cursor >= attr_data.len() {
                return Err(UpdateParseError::TreatAsWithdraw);
            }
            let len = attr_data[attr_cursor] as usize;
            attr_cursor += 1;
            len
        };

        if attr_cursor + attr_len > attr_data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let value = &attr_data[attr_cursor..attr_cursor + attr_len];
        attr_cursor += attr_len;

        let attr_opt: Option<PathAttribute> = match type_code {
            attr_type::ORIGIN => Some(parse_origin(value)?),
            attr_type::AS_PATH => Some(parse_as_path(value)?),
            attr_type::NEXT_HOP => Some(parse_next_hop(value)?),
            attr_type::MED => Some(parse_med(value)?),
            attr_type::LOCAL_PREF => Some(parse_local_pref(value)?),
            attr_type::ATOMIC_AGGREGATE => Some(parse_atomic_aggregate(value)?),
            attr_type::AGGREGATOR => Some(parse_aggregator(value)?),
            attr_type::COMMUNITY => Some(parse_community(value)?),
            attr_type::EXT_COMMUNITY => Some(parse_ext_community(value)?),
            attr_type::AS4_PATH => Some(parse_as4_path(value)?),
            attr_type::AS4_AGGREGATOR => Some(parse_as4_aggregator(value)?),
            attr_type::LARGE_COMMUNITY => Some(parse_large_community(value)?),
            attr_type::MP_REACH_NLRI => Some(parse_mp_reach_nlri(value)?),
            attr_type::MP_UNREACH_NLRI => Some(parse_mp_unreach_nlri(value)?),
            attr_type::ORIGINATOR_ID => {
                if value.len() != 4 {
                    return Err(UpdateParseError::AttributeDiscard);
                }
                Some(PathAttribute::OriginatorId(Ipv4Addr::new(
                    value[0], value[1], value[2], value[3],
                )))
            }
            attr_type::CLUSTER_LIST => {
                if !value.len().is_multiple_of(4) {
                    return Err(UpdateParseError::AttributeDiscard);
                }
                let ids: Vec<Ipv4Addr> = value
                    .chunks(4)
                    .map(|c| Ipv4Addr::new(c[0], c[1], c[2], c[3]))
                    .collect();
                Some(PathAttribute::ClusterList(ids))
            }
            // RFC 9234 §4: OTC (Only To Customer) — MUST be caught here, never fall through to Unknown.
            // This is the critical correctness constraint: OTC with type=35 and OPTIONAL|TRANSITIVE flags
            // would otherwise be forwarded via Unknown passthrough, violating RFC 9234.
            attr_type::OTC => {
                if value.len() != 4 {
                    return Err(UpdateParseError::AttributeDiscard);
                }
                let asn = u32::from_be_bytes([value[0], value[1], value[2], value[3]]);
                Some(PathAttribute::OnlyToCustomer(asn))
            }
            _ => {
                // Unknown attribute: RFC 4271 §5.1.8 / RFC 7606 §3 rules
                let is_optional = flags.contains(AttrFlags::OPTIONAL);
                let is_transitive = flags.contains(AttrFlags::TRANSITIVE);
                if is_optional && is_transitive {
                    // Forward with PARTIAL bit set (RFC 4271 §5.1.8)
                    let forwarding_flags = flags_byte | AttrFlags::PARTIAL.bits();
                    Some(PathAttribute::Unknown {
                        flags: forwarding_flags,
                        type_code,
                        value: value.to_vec(),
                    })
                } else if is_optional {
                    // Non-transitive unknown optional: discard silently
                    None
                } else {
                    // Well-known unknown: TreatAsWithdraw
                    return Err(UpdateParseError::TreatAsWithdraw);
                }
            }
        };
        if let Some(attr) = attr_opt {
            attributes.push(attr);
        }
    }

    // ── 4. CODEC-05: RFC 4760 §5 — NEXT_HOP MUST NOT appear with MP_REACH_NLRI ──
    let has_mp_reach = attributes
        .iter()
        .any(|a| matches!(a, PathAttribute::MpReachNlri { .. }));
    let has_next_hop = attributes
        .iter()
        .any(|a| matches!(a, PathAttribute::NextHop(_)));
    if has_mp_reach && has_next_hop {
        return Err(UpdateParseError::TreatAsWithdraw);
    }

    // ── 5. NLRI ──────────────────────────────────────────────────────────
    let nlri_data = &payload[cursor..];
    let nlri = parse_nlri_list(nlri_data)?;

    Ok(ParsedUpdate {
        withdrawn,
        attributes,
        nlri,
        nlri_add_path: Vec::new(),
        withdrawn_add_path: Vec::new(),
    })
}

/// RFC 7911: Parse a BGP UPDATE from an Add-Path-negotiated peer.
///
/// Identical to parse_update but decodes NLRI and withdrawn sections using
/// parse_nlri_list_with_path_id, populating nlri_add_path and withdrawn_add_path.
/// The plain nlri and withdrawn fields will be empty.
pub(crate) fn parse_update_add_path(
    payload: &[u8],
    _peer_is_ibgp: bool,
) -> Result<ParsedUpdate, UpdateParseError> {
    // ── 1. Withdrawn Routes (with path IDs) ──────────────────────────────
    if payload.len() < 2 {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let withdrawn_len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    let cursor_after_wlen = 2;
    if payload.len() < cursor_after_wlen + withdrawn_len {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let withdrawn_data = &payload[cursor_after_wlen..cursor_after_wlen + withdrawn_len];
    let withdrawn_add_path = parse_nlri_list_with_path_id(withdrawn_data)?;
    let mut cursor = cursor_after_wlen + withdrawn_len;

    // ── 2. Total Path Attribute Length ───────────────────────────────────
    if payload.len() < cursor + 2 {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let attr_total_len = u16::from_be_bytes([payload[cursor], payload[cursor + 1]]) as usize;
    cursor += 2;
    if payload.len() < cursor + attr_total_len {
        return Err(UpdateParseError::TreatAsWithdraw);
    }
    let attr_data = &payload[cursor..cursor + attr_total_len];
    cursor += attr_total_len;

    // ── 3. Parse Path Attributes TLV loop (same as parse_update) ─────────
    let mut attributes = Vec::new();
    let mut attr_cursor = 0;

    while attr_cursor < attr_data.len() {
        if attr_cursor + 2 > attr_data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let flags_byte = attr_data[attr_cursor];
        let type_code = attr_data[attr_cursor + 1];
        attr_cursor += 2;

        let flags = AttrFlags::from_bits_truncate(flags_byte);

        let attr_len: usize = if flags.contains(AttrFlags::EXT_LEN) {
            if attr_cursor + 2 > attr_data.len() {
                return Err(UpdateParseError::TreatAsWithdraw);
            }
            let len =
                u16::from_be_bytes([attr_data[attr_cursor], attr_data[attr_cursor + 1]]) as usize;
            attr_cursor += 2;
            len
        } else {
            if attr_cursor >= attr_data.len() {
                return Err(UpdateParseError::TreatAsWithdraw);
            }
            let len = attr_data[attr_cursor] as usize;
            attr_cursor += 1;
            len
        };

        if attr_cursor + attr_len > attr_data.len() {
            return Err(UpdateParseError::TreatAsWithdraw);
        }
        let value = &attr_data[attr_cursor..attr_cursor + attr_len];
        attr_cursor += attr_len;

        let attr_opt: Option<PathAttribute> = match type_code {
            attr_type::ORIGIN => Some(parse_origin(value)?),
            attr_type::AS_PATH => Some(parse_as_path(value)?),
            attr_type::NEXT_HOP => Some(parse_next_hop(value)?),
            attr_type::MED => Some(parse_med(value)?),
            attr_type::LOCAL_PREF => Some(parse_local_pref(value)?),
            attr_type::ATOMIC_AGGREGATE => Some(parse_atomic_aggregate(value)?),
            attr_type::AGGREGATOR => Some(parse_aggregator(value)?),
            attr_type::COMMUNITY => Some(parse_community(value)?),
            attr_type::EXT_COMMUNITY => Some(parse_ext_community(value)?),
            attr_type::AS4_PATH => Some(parse_as4_path(value)?),
            attr_type::AS4_AGGREGATOR => Some(parse_as4_aggregator(value)?),
            attr_type::LARGE_COMMUNITY => Some(parse_large_community(value)?),
            attr_type::MP_REACH_NLRI => Some(parse_mp_reach_nlri(value)?),
            attr_type::MP_UNREACH_NLRI => Some(parse_mp_unreach_nlri(value)?),
            attr_type::ORIGINATOR_ID => {
                if value.len() != 4 {
                    return Err(UpdateParseError::AttributeDiscard);
                }
                Some(PathAttribute::OriginatorId(Ipv4Addr::new(
                    value[0], value[1], value[2], value[3],
                )))
            }
            attr_type::CLUSTER_LIST => {
                if !value.len().is_multiple_of(4) {
                    return Err(UpdateParseError::AttributeDiscard);
                }
                let ids: Vec<Ipv4Addr> = value
                    .chunks(4)
                    .map(|c| Ipv4Addr::new(c[0], c[1], c[2], c[3]))
                    .collect();
                Some(PathAttribute::ClusterList(ids))
            }
            attr_type::OTC => {
                if value.len() != 4 {
                    return Err(UpdateParseError::AttributeDiscard);
                }
                let asn = u32::from_be_bytes([value[0], value[1], value[2], value[3]]);
                Some(PathAttribute::OnlyToCustomer(asn))
            }
            _ => {
                let is_optional = flags.contains(AttrFlags::OPTIONAL);
                let is_transitive = flags.contains(AttrFlags::TRANSITIVE);
                if is_optional && is_transitive {
                    let forwarding_flags = flags_byte | AttrFlags::PARTIAL.bits();
                    Some(PathAttribute::Unknown {
                        flags: forwarding_flags,
                        type_code,
                        value: value.to_vec(),
                    })
                } else if is_optional {
                    None
                } else {
                    return Err(UpdateParseError::TreatAsWithdraw);
                }
            }
        };
        if let Some(attr) = attr_opt {
            attributes.push(attr);
        }
    }

    // ── 4. RFC 4760 §5: NEXT_HOP MUST NOT appear with MP_REACH_NLRI ──────
    let has_mp_reach = attributes
        .iter()
        .any(|a| matches!(a, PathAttribute::MpReachNlri { .. }));
    let has_next_hop = attributes
        .iter()
        .any(|a| matches!(a, PathAttribute::NextHop(_)));
    if has_mp_reach && has_next_hop {
        return Err(UpdateParseError::TreatAsWithdraw);
    }

    // ── 5. NLRI (with path IDs) ───────────────────────────────────────────
    let nlri_data = &payload[cursor..];
    let nlri_add_path = parse_nlri_list_with_path_id(nlri_data)?;

    Ok(ParsedUpdate {
        withdrawn: Vec::new(),
        attributes,
        nlri: Vec::new(),
        nlri_add_path,
        withdrawn_add_path,
    })
}

// ───────────────────────────────────────────────────────────────────────────
// RFC 6793 AS4_PATH / AS4_AGGREGATOR reconstruction
// ───────────────────────────────────────────────────────────────────────────

/// RFC 6793 §4.2.3: merge AS4_PATH into AS_PATH and reconstruct AGGREGATOR from AS4_AGGREGATOR.
/// Called after parse_update(), before Adj-RIB-In insertion.
/// Removes As4Path and As4Aggregator from the attribute list after reconstruction.
pub(crate) fn reconstruct_as4_path(attributes: &mut Vec<PathAttribute>) {
    // --- AS4_PATH reconstruction ---
    let as4_path = attributes.iter().find_map(|a| {
        if let PathAttribute::As4Path(p) = a {
            Some(p.clone())
        } else {
            None
        }
    });
    if let Some(as4) = as4_path {
        // Count total ASNs in AS4_PATH
        let as4_count: usize = as4
            .0
            .iter()
            .map(|seg| match seg {
                AsPathSegment::Sequence(v) => v.len(),
                AsPathSegment::Set(v) => v.len(),
            })
            .sum();

        if let Some(PathAttribute::AsPath(ref mut path)) = attributes
            .iter_mut()
            .find(|a| matches!(a, PathAttribute::AsPath(_)))
        {
            // Collect all ASNs from AS_PATH into a flat vec
            let mut as_path_asns: Vec<u32> = Vec::new();
            for seg in &path.0 {
                match seg {
                    AsPathSegment::Sequence(v) | AsPathSegment::Set(v) => {
                        as_path_asns.extend(v);
                    }
                }
            }
            // Collect all ASNs from AS4_PATH
            let mut as4_asns: Vec<u32> = Vec::new();
            for seg in &as4.0 {
                match seg {
                    AsPathSegment::Sequence(v) | AsPathSegment::Set(v) => {
                        as4_asns.extend(v);
                    }
                }
            }
            // Replace rightmost as4_count entries of as_path with as4 entries
            let keep = as_path_asns.len().saturating_sub(as4_count);
            let mut merged: Vec<u32> = as_path_asns[..keep].to_vec();
            merged.extend(&as4_asns);
            // Rebuild as single AS_SEQUENCE (simplified — preserves correctness)
            *path = AsPath(vec![AsPathSegment::Sequence(merged)]);
        }
    }

    // --- AS4_AGGREGATOR reconstruction ---
    let as4_agg = attributes.iter().find_map(|a| {
        if let PathAttribute::As4Aggregator { asn, addr } = a {
            Some((*asn, *addr))
        } else {
            None
        }
    });
    if let Some((as4_asn, as4_addr)) = as4_agg {
        // Replace Aggregator ASN with AS4_AGGREGATOR ASN
        for attr in attributes.iter_mut() {
            if let PathAttribute::Aggregator {
                ref mut asn,
                ref mut addr,
            } = attr
            {
                *asn = as4_asn;
                *addr = as4_addr;
            }
        }
    }

    // Remove As4Path and As4Aggregator after reconstruction
    attributes.retain(|a| {
        !matches!(
            a,
            PathAttribute::As4Path(_) | PathAttribute::As4Aggregator { .. }
        )
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Encoding
// ───────────────────────────────────────────────────────────────────────────

/// Encode a single NLRI prefix to the variable-length wire format.
fn encode_prefix(net: &Ipv4Network) -> Vec<u8> {
    let prefix_len = net.prefix();
    let octets = (prefix_len as usize).div_ceil(8);
    let mut out = Vec::with_capacity(1 + octets);
    out.push(prefix_len);
    let addr_bytes = net.ip().octets();
    out.extend_from_slice(&addr_bytes[..octets]);
    out
}

/// Encode a NLRI list (withdrawn or NLRI section).
fn encode_nlri_list(prefixes: &[Ipv4Network]) -> Vec<u8> {
    prefixes.iter().flat_map(encode_prefix).collect()
}

/// Encode a single PathAttribute to TLV bytes.
/// Public alias for use by the Add-Path send path in manager.rs.
pub(crate) fn encode_attribute_pub(attr: &PathAttribute) -> Vec<u8> {
    encode_attribute(attr)
}

/// Encode a single PathAttribute to TLV bytes.
fn encode_attribute(attr: &PathAttribute) -> Vec<u8> {
    match attr {
        PathAttribute::Origin(origin) => {
            let value = [*origin as u8];
            let mut out = vec![AttrFlags::TRANSITIVE.bits(), attr_type::ORIGIN, 1];
            out.extend_from_slice(&value);
            out
        }
        PathAttribute::AsPath(path) => {
            let mut value = Vec::new();
            for seg in &path.0 {
                let (seg_type, asns) = match seg {
                    AsPathSegment::Set(a) => (AS_SET, a),
                    AsPathSegment::Sequence(a) => (AS_SEQUENCE, a),
                };
                value.push(seg_type);
                value.push(asns.len() as u8);
                for asn in asns {
                    value.extend_from_slice(&asn.to_be_bytes());
                }
            }
            encode_attr_tlv(AttrFlags::TRANSITIVE.bits(), attr_type::AS_PATH, &value)
        }
        PathAttribute::NextHop(addr) => {
            let value = addr.octets();
            let mut out = vec![AttrFlags::TRANSITIVE.bits(), attr_type::NEXT_HOP, 4];
            out.extend_from_slice(&value);
            out
        }
        PathAttribute::Med(v) => {
            let value = v.to_be_bytes();
            let mut out = vec![(AttrFlags::OPTIONAL).bits(), attr_type::MED, 4];
            out.extend_from_slice(&value);
            out
        }
        PathAttribute::LocalPref(v) => {
            let value = v.to_be_bytes();
            let mut out = vec![AttrFlags::TRANSITIVE.bits(), attr_type::LOCAL_PREF, 4];
            out.extend_from_slice(&value);
            out
        }
        PathAttribute::AtomicAggregate => {
            vec![AttrFlags::TRANSITIVE.bits(), attr_type::ATOMIC_AGGREGATE, 0]
        }
        PathAttribute::Aggregator { asn, addr } => {
            let mut value = Vec::with_capacity(8);
            value.extend_from_slice(&asn.to_be_bytes());
            value.extend_from_slice(&addr.octets());
            let mut out = vec![
                (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
                attr_type::AGGREGATOR,
                8,
            ];
            out.extend_from_slice(&value);
            out
        }
        PathAttribute::Community(communities) => {
            let mut value = Vec::with_capacity(communities.len() * 4);
            for c in communities {
                value.extend_from_slice(&c.to_be_bytes());
            }
            encode_attr_tlv(
                (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
                attr_type::COMMUNITY,
                &value,
            )
        }
        PathAttribute::OriginatorId(addr) => {
            let mut out = vec![AttrFlags::OPTIONAL.bits(), attr_type::ORIGINATOR_ID, 4];
            out.extend_from_slice(&addr.octets());
            out
        }
        PathAttribute::ClusterList(ids) => {
            let value: Vec<u8> = ids.iter().flat_map(|id| id.octets()).collect();
            encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::CLUSTER_LIST, &value)
        }
        PathAttribute::ExtCommunity(communities) => {
            let value: Vec<u8> = communities.iter().flat_map(|c| c.iter().copied()).collect();
            encode_attr_tlv(
                (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
                attr_type::EXT_COMMUNITY,
                &value,
            )
        }
        PathAttribute::LargeCommunity(communities) => {
            let mut value = Vec::with_capacity(communities.len() * 12);
            for c in communities {
                value.extend_from_slice(&c.global_admin.to_be_bytes());
                value.extend_from_slice(&c.local_data_1.to_be_bytes());
                value.extend_from_slice(&c.local_data_2.to_be_bytes());
            }
            encode_attr_tlv(
                (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
                attr_type::LARGE_COMMUNITY,
                &value,
            )
        }
        PathAttribute::As4Path(path) => {
            // Same encoding as AS_PATH but with type code 17
            let mut value = Vec::new();
            for seg in &path.0 {
                let (seg_type, asns) = match seg {
                    AsPathSegment::Set(a) => (AS_SET, a),
                    AsPathSegment::Sequence(a) => (AS_SEQUENCE, a),
                };
                value.push(seg_type);
                value.push(asns.len() as u8);
                for asn in asns {
                    value.extend_from_slice(&asn.to_be_bytes());
                }
            }
            encode_attr_tlv(
                (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
                attr_type::AS4_PATH,
                &value,
            )
        }
        PathAttribute::As4Aggregator { asn, addr } => {
            let mut value = Vec::with_capacity(8);
            value.extend_from_slice(&asn.to_be_bytes());
            value.extend_from_slice(&addr.octets());
            encode_attr_tlv(
                (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
                attr_type::AS4_AGGREGATOR,
                &value,
            )
        }
        PathAttribute::OnlyToCustomer(asn) => {
            // RFC 9234 §4: OTC is OPTIONAL | TRANSITIVE (0xC0), type code 35, 4-byte BE ASN
            encode_attr_tlv(
                (AttrFlags::OPTIONAL | AttrFlags::TRANSITIVE).bits(),
                attr_type::OTC,
                &asn.to_be_bytes(),
            )
        }
        PathAttribute::Unknown {
            flags,
            type_code,
            value,
        } => encode_attr_tlv(*flags, *type_code, value),
        PathAttribute::MpReachNlri {
            afi,
            safi,
            next_hop_global,
            next_hop_link_local,
            nlri,
        } => {
            let nh_bytes: Vec<u8> = match next_hop_link_local {
                Some(ll) => {
                    let mut v = Vec::with_capacity(32);
                    v.extend_from_slice(&next_hop_global.octets());
                    v.extend_from_slice(&ll.octets());
                    v
                }
                None => next_hop_global.octets().to_vec(),
            };
            let nh_len = nh_bytes.len() as u8; // 16 or 32

            let nlri_bytes: Vec<u8> = nlri
                .iter()
                .flat_map(|net| {
                    let plen = net.prefix();
                    let octets = (plen as usize).div_ceil(8);
                    let mut prefix_bytes = vec![plen];
                    prefix_bytes.extend_from_slice(&net.ip().octets()[..octets]);
                    prefix_bytes
                })
                .collect();

            let mut value = Vec::new();
            value.extend_from_slice(&afi.to_be_bytes());
            value.push(*safi);
            value.push(nh_len);
            value.extend_from_slice(&nh_bytes);
            value.push(0u8); // SNPA count = 0
            value.extend_from_slice(&nlri_bytes);

            // RFC 4760 §3: MP_REACH_NLRI is Optional Non-Transitive
            encode_attr_tlv(AttrFlags::OPTIONAL.bits(), attr_type::MP_REACH_NLRI, &value)
        }
        PathAttribute::MpUnreachNlri {
            afi,
            safi,
            withdrawn,
        } => {
            let withdrawn_bytes: Vec<u8> = withdrawn
                .iter()
                .flat_map(|net| {
                    let plen = net.prefix();
                    let octets = (plen as usize).div_ceil(8);
                    let mut prefix_bytes = vec![plen];
                    prefix_bytes.extend_from_slice(&net.ip().octets()[..octets]);
                    prefix_bytes
                })
                .collect();

            let mut value = Vec::new();
            value.extend_from_slice(&afi.to_be_bytes());
            value.push(*safi);
            value.extend_from_slice(&withdrawn_bytes);

            // RFC 4760 §4: MP_UNREACH_NLRI is Optional Non-Transitive
            encode_attr_tlv(
                AttrFlags::OPTIONAL.bits(),
                attr_type::MP_UNREACH_NLRI,
                &value,
            )
        }
    }
}

/// Encode an attribute TLV, using EXT_LEN if value > 255 bytes.
fn encode_attr_tlv(flags: u8, type_code: u8, value: &[u8]) -> Vec<u8> {
    if value.len() > 255 {
        let mut out = Vec::with_capacity(4 + value.len());
        out.push(flags | AttrFlags::EXT_LEN.bits());
        out.push(type_code);
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
        out.extend_from_slice(value);
        out
    } else {
        let mut out = Vec::with_capacity(3 + value.len());
        out.push(flags);
        out.push(type_code);
        out.push(value.len() as u8);
        out.extend_from_slice(value);
        out
    }
}

/// Encode a `ParsedUpdate` back to UPDATE body bytes (without the BGP header).
/// The BGP codec adds the 19-byte header separately.
/// RFC 7911: Encode a single IPv4 NLRI with a 4-byte path ID prefix.
///
/// Wire format: path_id(4 BE) + prefix_len(1) + addr_bytes(ceil(prefix_len/8)).
pub(crate) fn encode_nlri_with_path_id(path_id: u32, net: &Ipv4Network) -> Vec<u8> {
    let prefix_len = net.prefix();
    let octets = (prefix_len as usize).div_ceil(8);
    let mut out = Vec::with_capacity(4 + 1 + octets);
    out.extend_from_slice(&path_id.to_be_bytes());
    out.push(prefix_len);
    let addr_bytes = net.ip().octets();
    out.extend_from_slice(&addr_bytes[..octets]);
    out
}

/// RFC 7911: Encode a single IPv6 NLRI with a 4-byte path ID prefix.
///
/// Wire format: path_id(4 BE) + prefix_len(1) + addr_bytes(ceil(prefix_len/8)).
#[allow(dead_code)]
pub(crate) fn encode_nlri_v6_with_path_id(path_id: u32, net: &Ipv6Network) -> Vec<u8> {
    let prefix_len = net.prefix();
    let octets = (prefix_len as usize).div_ceil(8);
    let mut out = Vec::with_capacity(4 + 1 + octets);
    out.extend_from_slice(&path_id.to_be_bytes());
    out.push(prefix_len);
    let addr_bytes = net.ip().octets();
    out.extend_from_slice(&addr_bytes[..octets]);
    out
}

/// RFC 7911: Encode a BGP UPDATE message for Add-Path capable peers.
///
/// The withdrawn and NLRI sections use path-ID-prefixed format.
/// Each route entry is `(path_id, prefix, attributes)`.
/// Each withdrawn entry is `(path_id, prefix)`.
///
/// This follows the same structure as encode_update() but encodes NLRI
/// with 4-byte path IDs prepended to each prefix.
pub(crate) fn encode_update_add_path(
    routes: &[(u32, Ipv4Network, Vec<PathAttribute>)],
    withdrawn: &[(u32, Ipv4Network)],
) -> Vec<u8> {
    // Encode withdrawn with path IDs
    let withdrawn_bytes: Vec<u8> = withdrawn
        .iter()
        .flat_map(|(pid, net)| encode_nlri_with_path_id(*pid, net))
        .collect();

    // Group routes by identical attributes to minimize UPDATE messages.
    // For simplicity in this function, produce one UPDATE per unique attribute set.
    // In practice, pack_updates handles batching; this function produces one UPDATE.
    let attr_bytes: Vec<u8> = if let Some((_, _, attrs)) = routes.first() {
        attrs.iter().flat_map(encode_attribute).collect()
    } else {
        vec![]
    };

    // Encode NLRI with path IDs
    let nlri_bytes: Vec<u8> = routes
        .iter()
        .flat_map(|(pid, net, _)| encode_nlri_with_path_id(*pid, net))
        .collect();

    let mut out =
        Vec::with_capacity(2 + withdrawn_bytes.len() + 2 + attr_bytes.len() + nlri_bytes.len());
    out.extend_from_slice(&(withdrawn_bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(&withdrawn_bytes);
    out.extend_from_slice(&(attr_bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(&attr_bytes);
    out.extend_from_slice(&nlri_bytes);
    out
}

pub(crate) fn encode_update(update: &ParsedUpdate) -> Vec<u8> {
    let withdrawn_bytes = encode_nlri_list(&update.withdrawn);
    let attr_bytes: Vec<u8> = update
        .attributes
        .iter()
        .flat_map(encode_attribute)
        .collect();
    let nlri_bytes = encode_nlri_list(&update.nlri);

    let mut out =
        Vec::with_capacity(2 + withdrawn_bytes.len() + 2 + attr_bytes.len() + nlri_bytes.len());
    out.extend_from_slice(&(withdrawn_bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(&withdrawn_bytes);
    out.extend_from_slice(&(attr_bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(&attr_bytes);
    out.extend_from_slice(&nlri_bytes);
    out
}

// ───────────────────────────────────────────────────────────────────────────
// Unit tests (TDD — written before implementation)
// ───────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bgp::attributes::community;

    // ── Helper: build a minimal UPDATE body ────────────────────────────────

    /// Build a well-formed UPDATE body with no withdrawals, the given attributes,
    /// and no NLRI.
    fn build_update_body(attrs: &[&[u8]], nlri: &[&[u8]]) -> Vec<u8> {
        let mut attr_bytes: Vec<u8> = attrs.iter().flat_map(|a| a.iter().cloned()).collect();
        let nlri_bytes: Vec<u8> = nlri.iter().flat_map(|n| n.iter().cloned()).collect();
        let mut out = Vec::new();
        // No withdrawn routes
        out.extend_from_slice(&0u16.to_be_bytes());
        // Path attribute length
        out.extend_from_slice(&(attr_bytes.len() as u16).to_be_bytes());
        out.append(&mut attr_bytes);
        out.extend_from_slice(&nlri_bytes);
        out
    }

    /// Encode an attribute TLV directly for test construction.
    fn attr_tlv(flags: u8, type_code: u8, value: &[u8]) -> Vec<u8> {
        let mut out = vec![flags, type_code, value.len() as u8];
        out.extend_from_slice(value);
        out
    }

    fn origin_attr(o: u8) -> Vec<u8> {
        attr_tlv(0x40, 1, &[o]) // TRANSITIVE, ORIGIN, IGP
    }

    fn as_path_attr_seq(asns: &[u32]) -> Vec<u8> {
        let mut value = vec![AS_SEQUENCE, asns.len() as u8];
        for asn in asns {
            value.extend_from_slice(&asn.to_be_bytes());
        }
        attr_tlv(0x40, 2, &value)
    }

    fn next_hop_attr(addr: Ipv4Addr) -> Vec<u8> {
        attr_tlv(0x40, 3, &addr.octets())
    }

    /// Encode a single NLRI prefix (prefix_len byte + packed address bytes).
    fn nlri_prefix(prefix_len: u8, addr: Ipv4Addr) -> Vec<u8> {
        let octets = (prefix_len as usize).div_ceil(8);
        let addr_bytes = addr.octets();
        let mut out = vec![prefix_len];
        out.extend_from_slice(&addr_bytes[..octets]);
        out
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 1: well-formed UPDATE with all mandatory attributes
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_well_formed_update_mandatory_attrs() {
        let nh: Ipv4Addr = "10.0.0.1".parse().unwrap();
        let attrs = [
            origin_attr(0),             // ORIGIN = IGP
            as_path_attr_seq(&[65001]), // AS_PATH = [65001]
            next_hop_attr(nh),          // NEXT_HOP = 10.0.0.1
        ];
        let prefix = nlri_prefix(24, "192.168.1.0".parse().unwrap());
        let body = build_update_body(
            &attrs.iter().map(|a| a.as_slice()).collect::<Vec<_>>(),
            &[&prefix],
        );
        let result = parse_update(&body, false);
        let parsed = result.expect("should parse well-formed UPDATE");

        assert!(parsed.withdrawn.is_empty());
        assert_eq!(parsed.attributes.len(), 3);
        assert!(matches!(
            parsed.attributes[0],
            PathAttribute::Origin(Origin::Igp)
        ));
        assert!(matches!(&parsed.attributes[1], PathAttribute::AsPath(p) if p.0.len() == 1));
        assert!(matches!(parsed.attributes[2], PathAttribute::NextHop(addr) if addr == nh));
        assert_eq!(parsed.nlri.len(), 1);
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 2: 4-byte ASNs in AS_PATH
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_as_path_with_4byte_asns() {
        let asns: &[u32] = &[131072, 262144]; // large 4-byte ASNs
        let attrs = [as_path_attr_seq(asns)];
        let body = build_update_body(&attrs.iter().map(|a| a.as_slice()).collect::<Vec<_>>(), &[]);
        let parsed = parse_update(&body, false).expect("should parse");
        match &parsed.attributes[0] {
            PathAttribute::AsPath(path) => {
                assert_eq!(path.0.len(), 1);
                match &path.0[0] {
                    AsPathSegment::Sequence(a) => assert_eq!(a, asns),
                    _ => panic!("expected Sequence"),
                }
            }
            _ => panic!("expected AsPath"),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 3: LOCAL_PREF + ATOMIC_AGGREGATE present
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_local_pref_and_atomic_aggregate() {
        let local_pref_bytes = attr_tlv(0x40, attr_type::LOCAL_PREF, &100u32.to_be_bytes());
        let atomic_agg_bytes = attr_tlv(0x40, attr_type::ATOMIC_AGGREGATE, &[]);
        let attrs: &[&[u8]] = &[&local_pref_bytes, &atomic_agg_bytes];
        let body = build_update_body(attrs, &[]);
        let parsed = parse_update(&body, false).expect("should parse");
        assert!(matches!(
            &parsed.attributes[0],
            PathAttribute::LocalPref(100)
        ));
        assert!(matches!(
            &parsed.attributes[1],
            PathAttribute::AtomicAggregate
        ));
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 4: MED + COMMUNITY + AGGREGATOR present
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_med_community_aggregator() {
        let med_bytes = attr_tlv(0x80, attr_type::MED, &200u32.to_be_bytes()); // OPTIONAL
        let comm_value: Vec<u8> = community::NO_EXPORT.to_be_bytes().to_vec();
        let comm_bytes = attr_tlv(0xC0, attr_type::COMMUNITY, &comm_value); // OPTIONAL|TRANSITIVE
        let mut agg_value = 65001u32.to_be_bytes().to_vec();
        agg_value.extend_from_slice(&Ipv4Addr::new(10, 0, 0, 1).octets());
        let agg_bytes = attr_tlv(0xC0, attr_type::AGGREGATOR, &agg_value);
        let attrs: &[&[u8]] = &[&med_bytes, &comm_bytes, &agg_bytes];
        let body = build_update_body(attrs, &[]);
        let parsed = parse_update(&body, false).expect("should parse");
        assert!(matches!(&parsed.attributes[0], PathAttribute::Med(200)));
        assert!(matches!(&parsed.attributes[1], PathAttribute::Community(_)));
        assert!(matches!(
            &parsed.attributes[2],
            PathAttribute::Aggregator { asn: 65001, .. }
        ));
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 5: well-known NO_EXPORT community
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_no_export_community() {
        let comm_value: Vec<u8> = community::NO_EXPORT.to_be_bytes().to_vec();
        let comm_bytes = attr_tlv(0xC0, attr_type::COMMUNITY, &comm_value);
        let attrs: &[&[u8]] = &[&comm_bytes];
        let body = build_update_body(attrs, &[]);
        let parsed = parse_update(&body, false).expect("should parse");
        match &parsed.attributes[0] {
            PathAttribute::Community(communities) => {
                assert!(communities.contains(&community::NO_EXPORT));
            }
            _ => panic!("expected Community"),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 6: malformed ORIGIN (wrong length) → SessionReset
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_malformed_origin_returns_session_reset() {
        // ORIGIN with 2-byte value (should be 1) → malformed
        let bad_origin = attr_tlv(0x40, attr_type::ORIGIN, &[0, 0]);
        let attrs: &[&[u8]] = &[&bad_origin];
        let body = build_update_body(attrs, &[]);
        let result = parse_update(&body, false);
        match result {
            Err(UpdateParseError::SessionReset(notif)) => {
                assert_eq!(notif.error_code, 3);
                assert_eq!(notif.error_subcode, 6);
            }
            other => panic!("expected SessionReset, got {:?}", other),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 7: truncated AS_PATH segment → SessionReset
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_malformed_as_path_returns_session_reset() {
        // AS_PATH segment: type=AS_SEQUENCE, count=2, but only 4 bytes of ASN data (truncated, needs 8)
        let bad_aspath_value = &[AS_SEQUENCE, 2, 0, 0, 255, 1]; // only 1 ASN worth of data
        let bad_aspath = attr_tlv(0x40, attr_type::AS_PATH, bad_aspath_value);
        let attrs: &[&[u8]] = &[&bad_aspath];
        let body = build_update_body(attrs, &[]);
        let result = parse_update(&body, false);
        match result {
            Err(UpdateParseError::SessionReset(notif)) => {
                assert_eq!(notif.error_code, 3);
                assert_eq!(notif.error_subcode, 11);
            }
            other => panic!("expected SessionReset, got {:?}", other),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 8: malformed COMMUNITY (length not multiple of 4) → AttributeDiscard
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_malformed_community_returns_attribute_discard() {
        let bad_comm = attr_tlv(0xC0, attr_type::COMMUNITY, &[0xFF, 0xFF, 0xFF]); // 3 bytes, not multiple of 4
        let attrs: &[&[u8]] = &[&bad_comm];
        let body = build_update_body(attrs, &[]);
        let result = parse_update(&body, false);
        assert!(matches!(result, Err(UpdateParseError::AttributeDiscard)));
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 9: unknown optional-transitive attr → forwarded with PARTIAL bit set
    // RFC 4271 §5.1.8: unknown optional-transitive MUST be forwarded with PARTIAL bit
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn unknown_optional_transitive_forwarded() {
        // Flags: OPTIONAL(0x80) | TRANSITIVE(0x40) = 0xC0; type_code = 200 (unknown)
        let unknown = attr_tlv(0xC0, 200, &[0xDE, 0xAD]);
        let attrs: &[&[u8]] = &[&unknown];
        let body = build_update_body(attrs, &[]);
        let result = parse_update(&body, false);
        let parsed =
            result.expect("unknown optional-transitive should parse successfully, not error");
        let found = parsed.attributes.iter().any(|a| {
            matches!(a,
                PathAttribute::Unknown { type_code: 200, flags, .. }
                if flags & AttrFlags::PARTIAL.bits() != 0
            )
        });
        assert!(
            found,
            "PathAttribute::Unknown with type_code=200 and PARTIAL bit set not found in {:?}",
            parsed.attributes
        );
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test: PARTIAL bit is set (or stays set) on unknown optional-transitive
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn partial_bit_set_on_forwarded() {
        // Without PARTIAL (flags=0xC0): stored with PARTIAL set (flags=0xE0)
        let without_partial = attr_tlv(0xC0, 200, &[0xDE, 0xAD]);
        let body = build_update_body(&[&without_partial], &[]);
        let parsed = parse_update(&body, false).expect("should parse");
        let attr = parsed
            .attributes
            .iter()
            .find(|a| matches!(a, PathAttribute::Unknown { type_code: 200, .. }))
            .expect("should contain Unknown attr");
        if let PathAttribute::Unknown { flags, .. } = attr {
            assert_eq!(
                *flags, 0xE0u8,
                "flags should be 0xE0 (OPTIONAL|TRANSITIVE|PARTIAL)"
            );
        }

        // With PARTIAL already set (flags=0xE0): idempotent, still 0xE0
        let with_partial = attr_tlv(0xE0, 200, &[0xDE, 0xAD]);
        let body2 = build_update_body(&[&with_partial], &[]);
        let parsed2 = parse_update(&body2, false).expect("should parse with PARTIAL pre-set");
        let attr2 = parsed2
            .attributes
            .iter()
            .find(|a| matches!(a, PathAttribute::Unknown { type_code: 200, .. }))
            .expect("should contain Unknown attr");
        if let PathAttribute::Unknown { flags, .. } = attr2 {
            assert_eq!(
                *flags, 0xE0u8,
                "flags should still be 0xE0 when PARTIAL was pre-set"
            );
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 10: unknown optional-non-transitive attr → silently skipped
    // RFC 4271 §5.1.8: unknown optional-non-transitive must be discarded silently
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn unknown_optional_non_transitive_silently_skipped() {
        // Flags: OPTIONAL(0x80) only; type_code = 200 (unknown non-transitive)
        // Plus a valid ORIGIN to verify parse succeeds and keeps known attrs
        let unknown = attr_tlv(0x80, 200, &[0xBE, 0xEF]);
        let origin = origin_attr(0); // ORIGIN = IGP
        let attrs: &[&[u8]] = &[&origin, &unknown];
        let body = build_update_body(attrs, &[]);
        let result = parse_update(&body, false);
        let parsed = result.expect(
            "unknown optional-non-transitive should parse successfully (silently discarded)",
        );
        // Only ORIGIN should be present; unknown non-transitive silently dropped
        assert!(
            parsed
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Origin(Origin::Igp))),
            "ORIGIN should be present"
        );
        assert!(
            !parsed
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Unknown { type_code: 200, .. })),
            "Unknown optional-non-transitive should NOT be in attributes"
        );
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test: unknown well-known (TRANSITIVE only, not OPTIONAL) → TreatAsWithdraw
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn unknown_well_known_returns_treat_as_withdraw() {
        // Flags: TRANSITIVE(0x40) only (not OPTIONAL) = well-known; type_code = 200 (unknown)
        let unknown = attr_tlv(0x40, 200, &[0xAB, 0xCD]);
        let attrs: &[&[u8]] = &[&unknown];
        let body = build_update_body(attrs, &[]);
        let result = parse_update(&body, false);
        assert!(
            matches!(result, Err(UpdateParseError::TreatAsWithdraw)),
            "Well-known unknown attribute should return TreatAsWithdraw"
        );
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test: unknown optional-transitive round-trip through encode/parse
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn unknown_optional_transitive_round_trip() {
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::Unknown {
                flags: 0xE0, // OPTIONAL | TRANSITIVE | PARTIAL
                type_code: 200,
                value: vec![0xDE, 0xAD],
            }],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip should parse");
        let found = parsed.attributes.iter().any(|a| {
            matches!(a,
                PathAttribute::Unknown { type_code: 200, flags: 0xE0, value }
                if value == &[0xDE, 0xAD]
            )
        });
        assert!(
            found,
            "Unknown attr should survive round-trip with same type_code, value, and PARTIAL bit"
        );
    }

    // ─────────────────────────────────────────────────────────────────────
    // OTC attribute (type 35) tests — RFC 9234 §4
    // ─────────────────────────────────────────────────────────────────────

    #[test]
    fn otc_parse_produces_only_to_customer() {
        // flags=0xC0 (OPTIONAL|TRANSITIVE), type=35, len=4, ASN=65001
        let value = 65001u32.to_be_bytes();
        let otc = attr_tlv(0xC0, 35, &value);
        let body = build_update_body(&[&otc], &[]);
        let result = parse_update(&body, false).expect("OTC should parse successfully");
        assert!(
            result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(asn) if *asn == 65001)),
            "OTC should produce PathAttribute::OnlyToCustomer(65001)"
        );
    }

    #[test]
    fn otc_parse_does_not_produce_unknown() {
        // OTC (type 35) with OPTIONAL|TRANSITIVE flags must NOT produce Unknown
        let value = 65001u32.to_be_bytes();
        let otc = attr_tlv(0xC0, 35, &value);
        let body = build_update_body(&[&otc], &[]);
        let result = parse_update(&body, false).expect("OTC should parse");
        assert!(
            !result
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::Unknown { type_code: 35, .. })),
            "OTC type 35 must NOT produce PathAttribute::Unknown"
        );
    }

    #[test]
    fn otc_wrong_length_returns_attribute_discard() {
        // OTC with 3-byte value (not 4 bytes) should return AttributeDiscard
        let otc = attr_tlv(0xC0, 35, &[0x00, 0x00, 0xFF]); // 3 bytes, not 4
        let body = build_update_body(&[&otc], &[]);
        let result = parse_update(&body, false);
        assert_eq!(
            result,
            Err(UpdateParseError::AttributeDiscard),
            "OTC with wrong length should return AttributeDiscard"
        );
    }

    #[test]
    fn otc_encode_produces_correct_tlv() {
        // OnlyToCustomer(65001) should encode to [0xC0, 35, 4, 0, 0, 253, 233]
        // 65001 = 0x0000FDE9 = [0, 0, 253, 233]
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::OnlyToCustomer(65001)],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&update);
        // The attribute TLV starts after the 4-byte withdrawn/attr-len header
        // Find the OTC bytes in the encoding:
        // withdrawn_len(2) + attr_total_len(2) + flags(1) + type(1) + len(1) + value(4)
        // We look for the pattern [0xC0, 35, 4] in the encoded bytes
        let found = encoded.windows(3).any(|w| w == [0xC0, 35, 4]);
        assert!(
            found,
            "OTC should encode with flags=0xC0, type=35, len=4; got: {:?}",
            encoded
        );
    }

    #[test]
    fn otc_round_trip_preserves_asn() {
        // OTC round-trip: encode OnlyToCustomer(200000) then parse back
        let asn = 200000u32;
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::OnlyToCustomer(asn)],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("OTC round-trip should parse");
        assert!(
            parsed
                .attributes
                .iter()
                .any(|a| matches!(a, PathAttribute::OnlyToCustomer(v) if *v == asn)),
            "OTC ASN should survive round-trip"
        );
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 11: truncated bytes (too short for withdrawn length) → Err, no panic
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_truncated_bytes_returns_err_no_panic() {
        // Only 1 byte — not enough for withdrawn length field (needs 2)
        let result = parse_update(&[0x00], false);
        assert!(result.is_err());
    }

    // ─────────────────────────────────────────────────────────────────────
    // Test 12: zero-length attribute value for typed attribute → Err, no panic
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_zero_length_origin_returns_err() {
        let bad_origin = attr_tlv(0x40, attr_type::ORIGIN, &[]); // ORIGIN with 0 bytes
        let attrs: &[&[u8]] = &[&bad_origin];
        let body = build_update_body(attrs, &[]);
        let result = parse_update(&body, false);
        assert!(result.is_err());
        // Should not panic — reaching here means we survived
    }

    // ─────────────────────────────────────────────────────────────────────
    // Tests: RFC 4456 ORIGINATOR_ID (type 9) and CLUSTER_LIST (type 10)
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn parse_originator_id_type9() {
        let body = build_update_body(&[&attr_tlv(0x80, 9, &[10, 0, 0, 1])], &[]);
        let result = parse_update(&body, false).unwrap();
        assert!(result.attributes.iter().any(|a| matches!(a,
            PathAttribute::OriginatorId(addr) if *addr == Ipv4Addr::new(10,0,0,1)
        )));
    }

    #[test]
    fn parse_originator_id_wrong_length_discards() {
        let body = build_update_body(&[&attr_tlv(0x80, 9, &[10, 0, 0])], &[]);
        assert_eq!(
            parse_update(&body, false),
            Err(UpdateParseError::AttributeDiscard)
        );
    }

    #[test]
    fn parse_cluster_list_two_ids() {
        let value = [10u8, 0, 0, 1, 10, 0, 0, 2];
        let body = build_update_body(&[&attr_tlv(0x80, 10, &value)], &[]);
        let result = parse_update(&body, false).unwrap();
        assert!(result.attributes.iter().any(|a| matches!(a,
            PathAttribute::ClusterList(ids) if ids.len() == 2
        )));
    }

    #[test]
    fn parse_cluster_list_not_multiple_of_4_discards() {
        let body = build_update_body(&[&attr_tlv(0x80, 10, &[10, 0, 0])], &[]);
        assert_eq!(
            parse_update(&body, false),
            Err(UpdateParseError::AttributeDiscard)
        );
    }

    #[test]
    fn encode_originator_id_round_trips() {
        let orig = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::OriginatorId("10.0.0.5".parse().unwrap())],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let bytes = encode_update(&orig);
        let parsed = parse_update(&bytes, false).unwrap();
        assert!(parsed.attributes.iter().any(|a| matches!(a,
            PathAttribute::OriginatorId(a) if *a == "10.0.0.5".parse::<Ipv4Addr>().unwrap()
        )));
    }

    #[test]
    fn encode_cluster_list_round_trips() {
        let ids = vec![
            "10.0.0.1".parse::<Ipv4Addr>().unwrap(),
            "10.0.0.2".parse().unwrap(),
        ];
        let orig = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::ClusterList(ids.clone())],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let bytes = encode_update(&orig);
        let parsed = parse_update(&bytes, false).unwrap();
        assert!(parsed.attributes.iter().any(|a| matches!(a,
            PathAttribute::ClusterList(l) if l == &ids
        )));
    }

    // ─────────────────────────────────────────────────────────────────────
    // Tests: Extended Communities (RFC 4360, type 16)
    // ─────────────────────────────────────────────────────────────────────

    #[test]
    fn parse_ext_community_single() {
        // Route Target 1:65000 encoded as 8 bytes
        let value = [0x00u8, 0x02, 0x00, 0x01, 0x00, 0x00, 0xFD, 0xE8];
        let body = build_update_body(&[&attr_tlv(0xC0, 16, &value)], &[]);
        let result = parse_update(&body, false).expect("should parse ext community");
        match &result.attributes[0] {
            PathAttribute::ExtCommunity(entries) => {
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0], value);
            }
            other => panic!("expected ExtCommunity, got {:?}", other),
        }
    }

    #[test]
    fn parse_ext_community_multiple() {
        // 16 bytes = 2 communities
        let value = [
            0x00u8, 0x02, 0x00, 0x01, 0x00, 0x00, 0xFD, 0xE8, 0x00, 0x02, 0x00, 0x02, 0x00, 0x00,
            0xFD, 0xE9,
        ];
        let body = build_update_body(&[&attr_tlv(0xC0, 16, &value)], &[]);
        let result = parse_update(&body, false).expect("should parse ext communities");
        match &result.attributes[0] {
            PathAttribute::ExtCommunity(entries) => assert_eq!(entries.len(), 2),
            other => panic!("expected ExtCommunity, got {:?}", other),
        }
    }

    #[test]
    fn parse_ext_community_malformed() {
        // 7 bytes is not a multiple of 8
        let value = [0x00u8, 0x02, 0x00, 0x01, 0x00, 0x00, 0xFD];
        let body = build_update_body(&[&attr_tlv(0xC0, 16, &value)], &[]);
        assert_eq!(
            parse_update(&body, false),
            Err(UpdateParseError::AttributeDiscard)
        );
    }

    #[test]
    fn parse_ext_community_empty() {
        // 0 bytes is valid — empty ext community list
        let body = build_update_body(&[&attr_tlv(0xC0, 16, &[])], &[]);
        let result = parse_update(&body, false).expect("empty ext community should parse");
        match &result.attributes[0] {
            PathAttribute::ExtCommunity(entries) => assert_eq!(entries.len(), 0),
            other => panic!("expected ExtCommunity, got {:?}", other),
        }
    }

    #[test]
    fn ext_community_round_trip() {
        let entry1: [u8; 8] = [0x00, 0x02, 0x00, 0x01, 0x00, 0x00, 0xFD, 0xE8];
        let entry2: [u8; 8] = [0x00, 0x02, 0x00, 0x02, 0x00, 0x00, 0xFD, 0xE9];
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::ExtCommunity(vec![entry1, entry2])],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip should parse");
        assert_eq!(parsed.attributes, original.attributes);
    }

    // ─────────────────────────────────────────────────────────────────────
    // Tests: Large Communities (RFC 8092, type 32)
    // ─────────────────────────────────────────────────────────────────────

    #[test]
    fn parse_large_community_single() {
        // global_admin=65000, local_data_1=1, local_data_2=2
        let mut value = Vec::new();
        value.extend_from_slice(&65000u32.to_be_bytes());
        value.extend_from_slice(&1u32.to_be_bytes());
        value.extend_from_slice(&2u32.to_be_bytes());
        let body = build_update_body(&[&attr_tlv(0xC0, 32, &value)], &[]);
        let result = parse_update(&body, false).expect("should parse large community");
        match &result.attributes[0] {
            PathAttribute::LargeCommunity(entries) => {
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].global_admin, 65000);
                assert_eq!(entries[0].local_data_1, 1);
                assert_eq!(entries[0].local_data_2, 2);
            }
            other => panic!("expected LargeCommunity, got {:?}", other),
        }
    }

    #[test]
    fn parse_large_community_multiple() {
        // 24 bytes = 2 communities
        let mut value = Vec::new();
        value.extend_from_slice(&65000u32.to_be_bytes());
        value.extend_from_slice(&1u32.to_be_bytes());
        value.extend_from_slice(&2u32.to_be_bytes());
        value.extend_from_slice(&65001u32.to_be_bytes());
        value.extend_from_slice(&3u32.to_be_bytes());
        value.extend_from_slice(&4u32.to_be_bytes());
        let body = build_update_body(&[&attr_tlv(0xC0, 32, &value)], &[]);
        let result = parse_update(&body, false).expect("should parse 2 large communities");
        match &result.attributes[0] {
            PathAttribute::LargeCommunity(entries) => assert_eq!(entries.len(), 2),
            other => panic!("expected LargeCommunity, got {:?}", other),
        }
    }

    #[test]
    fn parse_large_community_malformed() {
        // 11 bytes is not a multiple of 12
        let value = [0u8; 11];
        let body = build_update_body(&[&attr_tlv(0xC0, 32, &value)], &[]);
        assert_eq!(
            parse_update(&body, false),
            Err(UpdateParseError::AttributeDiscard)
        );
    }

    #[test]
    fn large_community_round_trip() {
        use crate::bgp::attributes::LargeCommunity;
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::LargeCommunity(vec![
                LargeCommunity {
                    global_admin: 65000,
                    local_data_1: 1,
                    local_data_2: 2,
                },
                LargeCommunity {
                    global_admin: 65001,
                    local_data_1: 3,
                    local_data_2: 4,
                },
            ])],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip should parse");
        assert_eq!(parsed.attributes, original.attributes);
    }

    // ─────────────────────────────────────────────────────────────────────
    // ─────────────────────────────────────────────────────────────────────
    // Tests: AS4_PATH (type 17) and AS4_AGGREGATOR (type 18) — RFC 6793
    // ─────────────────────────────────────────────────────────────────────

    fn as4_path_attr_seq(asns: &[u32]) -> Vec<u8> {
        let mut value = vec![AS_SEQUENCE, asns.len() as u8];
        for asn in asns {
            value.extend_from_slice(&asn.to_be_bytes());
        }
        attr_tlv(0xC0, 17, &value) // OPTIONAL|TRANSITIVE, type=17
    }

    fn as4_aggregator_attr(asn: u32, addr: Ipv4Addr) -> Vec<u8> {
        let mut value = Vec::with_capacity(8);
        value.extend_from_slice(&asn.to_be_bytes());
        value.extend_from_slice(&addr.octets());
        attr_tlv(0xC0, 18, &value) // OPTIONAL|TRANSITIVE, type=18
    }

    #[test]
    fn parse_as4_path_parses_correctly() {
        // AS4_PATH with Sequence [65001, 131072]
        let attr = as4_path_attr_seq(&[65001, 131072]);
        let body = build_update_body(&[&attr], &[]);
        let result = parse_update(&body, false).expect("should parse");
        match &result.attributes[0] {
            PathAttribute::As4Path(path) => {
                assert_eq!(path.0.len(), 1);
                match &path.0[0] {
                    AsPathSegment::Sequence(asns) => assert_eq!(asns, &[65001u32, 131072u32]),
                    _ => panic!("expected Sequence"),
                }
            }
            other => panic!("expected As4Path, got {:?}", other),
        }
    }

    #[test]
    fn parse_as4_aggregator_parses_correctly() {
        // AS4_AGGREGATOR: ASN=131072, addr=10.0.0.1
        let addr: Ipv4Addr = "10.0.0.1".parse().unwrap();
        let attr = as4_aggregator_attr(131072, addr);
        let body = build_update_body(&[&attr], &[]);
        let result = parse_update(&body, false).expect("should parse");
        match &result.attributes[0] {
            PathAttribute::As4Aggregator { asn, addr: a } => {
                assert_eq!(*asn, 131072);
                assert_eq!(*a, addr);
            }
            other => panic!("expected As4Aggregator, got {:?}", other),
        }
    }

    #[test]
    fn as4_path_reconstruction_merges_as4_into_as_path() {
        // AS_PATH = [Seq([23456, 65002])], AS4_PATH = [Seq([131072, 65002])]
        // After reconstruction: AS_PATH = [Seq([131072, 65002])], As4Path removed
        let mut attrs = vec![
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![23456, 65002])])),
            PathAttribute::As4Path(AsPath(vec![AsPathSegment::Sequence(vec![131072, 65002])])),
        ];
        reconstruct_as4_path(&mut attrs);
        // As4Path should be removed
        assert!(!attrs.iter().any(|a| matches!(a, PathAttribute::As4Path(_))));
        // AS_PATH should now contain [131072, 65002]
        match attrs.iter().find_map(|a| {
            if let PathAttribute::AsPath(p) = a {
                Some(p)
            } else {
                None
            }
        }) {
            Some(path) => match &path.0[0] {
                AsPathSegment::Sequence(asns) => assert_eq!(asns, &[131072u32, 65002u32]),
                _ => panic!("expected Sequence"),
            },
            None => panic!("AS_PATH must be present"),
        }
    }

    #[test]
    fn as4_path_reconstruction_noop_when_no_as4() {
        // No AS4_PATH: reconstruction is a no-op
        let original_asns = vec![65001u32, 65002u32];
        let mut attrs = vec![PathAttribute::AsPath(AsPath(vec![
            AsPathSegment::Sequence(original_asns.clone()),
        ]))];
        reconstruct_as4_path(&mut attrs);
        // AS_PATH unchanged
        match attrs.iter().find_map(|a| {
            if let PathAttribute::AsPath(p) = a {
                Some(p)
            } else {
                None
            }
        }) {
            Some(path) => match &path.0[0] {
                AsPathSegment::Sequence(asns) => assert_eq!(asns, &original_asns),
                _ => panic!("expected Sequence"),
            },
            None => panic!("AS_PATH must be present"),
        }
    }

    #[test]
    fn as4_aggregator_reconstruction_replaces_aggregator_asn() {
        // AGGREGATOR = {23456, 10.0.0.1}, AS4_AGGREGATOR = {131072, 10.0.0.1}
        // After reconstruction: AGGREGATOR.asn = 131072, AS4_AGGREGATOR removed
        let addr: Ipv4Addr = "10.0.0.1".parse().unwrap();
        let mut attrs = vec![
            PathAttribute::Aggregator { asn: 23456, addr },
            PathAttribute::As4Aggregator { asn: 131072, addr },
        ];
        reconstruct_as4_path(&mut attrs);
        // As4Aggregator should be removed
        assert!(!attrs
            .iter()
            .any(|a| matches!(a, PathAttribute::As4Aggregator { .. })));
        // Aggregator.asn should be 131072
        match attrs
            .iter()
            .find(|a| matches!(a, PathAttribute::Aggregator { .. }))
        {
            Some(PathAttribute::Aggregator { asn, .. }) => assert_eq!(*asn, 131072),
            _ => panic!("Aggregator must be present with updated ASN"),
        }
    }

    #[test]
    fn as4_path_round_trip() {
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::As4Path(AsPath(vec![
                AsPathSegment::Sequence(vec![131072, 65002]),
            ]))],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip should parse");
        assert_eq!(parsed.attributes, original.attributes);
    }

    #[test]
    fn as4_aggregator_round_trip() {
        let addr: Ipv4Addr = "10.0.0.1".parse().unwrap();
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::As4Aggregator { asn: 131072, addr }],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip should parse");
        assert_eq!(parsed.attributes, original.attributes);
    }

    #[test]
    fn as4_reconstruction_partial_replacement() {
        // AS_PATH = [Seq([65001, 23456, 23456])], AS4_PATH = [Seq([131072, 262144])]
        // as4_count = 2, keep rightmost 2 AS_PATH replaced by 2 as4 ASNs
        // merged = [65001] + [131072, 262144] = [65001, 131072, 262144]
        let mut attrs = vec![
            PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![
                65001, 23456, 23456,
            ])])),
            PathAttribute::As4Path(AsPath(vec![AsPathSegment::Sequence(vec![131072, 262144])])),
        ];
        reconstruct_as4_path(&mut attrs);
        assert!(!attrs.iter().any(|a| matches!(a, PathAttribute::As4Path(_))));
        match attrs.iter().find_map(|a| {
            if let PathAttribute::AsPath(p) = a {
                Some(p)
            } else {
                None
            }
        }) {
            Some(path) => match &path.0[0] {
                AsPathSegment::Sequence(asns) => {
                    assert_eq!(asns, &[65001u32, 131072u32, 262144u32])
                }
                _ => panic!("expected Sequence"),
            },
            None => panic!("AS_PATH must be present"),
        }
    }

    // ─────────────────────────────────────────────────────────────────────
    // Helper: wrap attr bytes in a minimal UPDATE body (no withdrawn, no NLRI)
    // ─────────────────────────────────────────────────────────────────────
    fn build_update_with_attrs(attr_bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0u16.to_be_bytes()); // withdrawn_len = 0
        out.extend_from_slice(&(attr_bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(attr_bytes);
        out
    }

    // ─────────────────────────────────────────────────────────────────────
    // Tests: MP_REACH_NLRI (type 14) and MP_UNREACH_NLRI (type 15) — RFC 4760
    // ─────────────────────────────────────────────────────────────────────

    /// Build MP_REACH_NLRI attribute TLV with 16-byte next-hop.
    fn mp_reach_attr_16byte(
        afi: u16,
        safi: u8,
        nh: Ipv6Addr,
        nlri_prefix: Option<(u8, Ipv6Addr)>,
    ) -> Vec<u8> {
        let mut value = Vec::new();
        value.extend_from_slice(&afi.to_be_bytes()); // AFI
        value.push(safi); // SAFI
        value.push(16u8); // next-hop len = 16
        value.extend_from_slice(&nh.octets()); // 16-byte next-hop
        value.push(0u8); // SNPA count = 0
        if let Some((plen, addr)) = nlri_prefix {
            let octets = (plen as usize).div_ceil(8);
            value.push(plen);
            value.extend_from_slice(&addr.octets()[..octets]);
        }
        attr_tlv(0x80, attr_type::MP_REACH_NLRI, &value) // OPTIONAL, type 14
    }

    /// Build MP_REACH_NLRI attribute TLV with 32-byte next-hop (global + link-local).
    fn mp_reach_attr_32byte(
        afi: u16,
        safi: u8,
        global: Ipv6Addr,
        ll: Ipv6Addr,
        nlri_prefix: Option<(u8, Ipv6Addr)>,
    ) -> Vec<u8> {
        let mut value = Vec::new();
        value.extend_from_slice(&afi.to_be_bytes());
        value.push(safi);
        value.push(32u8); // next-hop len = 32
        value.extend_from_slice(&global.octets()); // first 16 bytes: global
        value.extend_from_slice(&ll.octets()); // next 16 bytes: link-local
        value.push(0u8); // SNPA count = 0
        if let Some((plen, addr)) = nlri_prefix {
            let octets = (plen as usize).div_ceil(8);
            value.push(plen);
            value.extend_from_slice(&addr.octets()[..octets]);
        }
        attr_tlv(0x80, attr_type::MP_REACH_NLRI, &value)
    }

    /// Build MP_UNREACH_NLRI attribute TLV.
    fn mp_unreach_attr(afi: u16, safi: u8, withdrawn: &[(u8, Ipv6Addr)]) -> Vec<u8> {
        let mut value = Vec::new();
        value.extend_from_slice(&afi.to_be_bytes());
        value.push(safi);
        for &(plen, addr) in withdrawn {
            let octets = (plen as usize).div_ceil(8);
            value.push(plen);
            value.extend_from_slice(&addr.octets()[..octets]);
        }
        attr_tlv(0x80, attr_type::MP_UNREACH_NLRI, &value) // OPTIONAL, type 15
    }

    #[test]
    fn parse_mp_reach_nlri_16byte_nexthop() {
        let nh: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let nlri_addr: Ipv6Addr = "2001:db8::".parse().unwrap();
        let attr = mp_reach_attr_16byte(2, 1, nh, Some((32, nlri_addr)));
        let body = build_update_with_attrs(&attr);
        let result =
            parse_update(&body, false).expect("should parse MP_REACH_NLRI with 16-byte next-hop");
        let found = result.attributes.iter().any(|a| matches!(a,
            PathAttribute::MpReachNlri { afi: 2, safi: 1, next_hop_global, next_hop_link_local: None, nlri }
            if *next_hop_global == nh && nlri.len() == 1
        ));
        assert!(
            found,
            "Expected MpReachNlri with 16-byte nh, got: {:?}",
            result.attributes
        );
    }

    #[test]
    fn parse_mp_reach_nlri_32byte_nexthop() {
        let global: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let ll: Ipv6Addr = "fe80::1".parse().unwrap();
        let nlri_addr: Ipv6Addr = "2001:db8::".parse().unwrap();
        let attr = mp_reach_attr_32byte(2, 1, global, ll, Some((32, nlri_addr)));
        let body = build_update_with_attrs(&attr);
        let result =
            parse_update(&body, false).expect("should parse MP_REACH_NLRI with 32-byte next-hop");
        let found = result.attributes.iter().any(|a| matches!(a,
            PathAttribute::MpReachNlri { afi: 2, safi: 1, next_hop_global, next_hop_link_local: Some(link_local), nlri }
            if *next_hop_global == global && *link_local == ll && nlri.len() == 1
        ));
        assert!(
            found,
            "Expected MpReachNlri with 32-byte nh, got: {:?}",
            result.attributes
        );
    }

    #[test]
    fn parse_mp_reach_nlri_ll_only_pattern() {
        // FRR/BIRD pattern: 32-byte next-hop with :: (unspecified) global + fe80::42 link-local
        // Should normalize to: next_hop_global = fe80::42, next_hop_link_local = None
        let unspecified = Ipv6Addr::UNSPECIFIED;
        let ll: Ipv6Addr = "fe80::42".parse().unwrap();
        let nlri_addr: Ipv6Addr = "2001:db8::".parse().unwrap();
        let attr = mp_reach_attr_32byte(2, 1, unspecified, ll, Some((32, nlri_addr)));
        let body = build_update_with_attrs(&attr);
        let result = parse_update(&body, false).expect("should parse FRR/BIRD ll-only pattern");
        let found = result.attributes.iter().any(|a| matches!(a,
            PathAttribute::MpReachNlri { afi: 2, safi: 1, next_hop_global, next_hop_link_local: None, .. }
            if *next_hop_global == ll
        ));
        assert!(
            found,
            "Expected MpReachNlri normalized to fe80::42 global, got: {:?}",
            result.attributes
        );
    }

    #[test]
    fn parse_mp_unreach_nlri_with_prefixes() {
        let p1: Ipv6Addr = "2001:db8:1::".parse().unwrap();
        let p2: Ipv6Addr = "2001:db8:2::".parse().unwrap();
        let attr = mp_unreach_attr(2, 1, &[(48, p1), (48, p2)]);
        let body = build_update_with_attrs(&attr);
        let result =
            parse_update(&body, false).expect("should parse MP_UNREACH_NLRI with prefixes");
        let found = result.attributes.iter().any(|a| {
            matches!(a,
                PathAttribute::MpUnreachNlri { afi: 2, safi: 1, withdrawn }
                if withdrawn.len() == 2
            )
        });
        assert!(
            found,
            "Expected MpUnreachNlri with 2 prefixes, got: {:?}",
            result.attributes
        );
    }

    #[test]
    fn parse_ipv6_eor_marker() {
        // IPv6 EoR: MP_UNREACH_NLRI with AFI=2, SAFI=1, empty withdrawn list
        let attr = mp_unreach_attr(2, 1, &[]);
        let body = build_update_with_attrs(&attr);
        let result = parse_update(&body, false).expect("IPv6 EoR should parse without error");
        let found = result.attributes.iter().any(|a| {
            matches!(a,
                PathAttribute::MpUnreachNlri { afi: 2, safi: 1, withdrawn }
                if withdrawn.is_empty()
            )
        });
        assert!(
            found,
            "Expected empty MpUnreachNlri (EoR marker), got: {:?}",
            result.attributes
        );
    }

    #[test]
    fn parse_mp_reach_nlri_bad_nhlen() {
        // next-hop length = 8 (invalid, must be 16 or 32 for IPv6)
        let nh_bytes = [0u8; 8];
        let mut value = Vec::new();
        value.extend_from_slice(&2u16.to_be_bytes()); // AFI=2
        value.push(1u8); // SAFI=1
        value.push(8u8); // nhlen=8 (INVALID)
        value.extend_from_slice(&nh_bytes);
        value.push(0u8); // SNPA=0
        let attr = attr_tlv(0x80, attr_type::MP_REACH_NLRI, &value);
        let body = build_update_with_attrs(&attr);
        let result = parse_update(&body, false);
        assert!(
            matches!(result, Err(UpdateParseError::AttributeDiscard)),
            "Expected AttributeDiscard for bad nhlen=8, got: {:?}",
            result
        );
    }

    #[test]
    fn parse_mp_reach_nlri_prefix_len_gt_128() {
        // NLRI with prefix_len = 200 (> 128, invalid for IPv6)
        let nh: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let mut value = Vec::new();
        value.extend_from_slice(&2u16.to_be_bytes()); // AFI=2
        value.push(1u8); // SAFI=1
        value.push(16u8); // nhlen=16
        value.extend_from_slice(&nh.octets());
        value.push(0u8); // SNPA=0
        value.push(200u8); // prefix_len=200 (INVALID)
        let attr = attr_tlv(0x80, attr_type::MP_REACH_NLRI, &value);
        let body = build_update_with_attrs(&attr);
        let result = parse_update(&body, false);
        assert!(
            matches!(result, Err(UpdateParseError::TreatAsWithdraw)),
            "Expected TreatAsWithdraw for prefix_len=200, got: {:?}",
            result
        );
    }

    #[test]
    fn next_hop_and_mp_reach_nlri_rejected() {
        // CODEC-05: UPDATE with both NextHop (type 3) and MpReachNlri must return TreatAsWithdraw
        let nh_v4 = next_hop_attr("10.0.0.1".parse().unwrap());
        let nh_v6: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let mp_reach = mp_reach_attr_16byte(2, 1, nh_v6, None);
        let mut attr_bytes = Vec::new();
        attr_bytes.extend_from_slice(&nh_v4);
        attr_bytes.extend_from_slice(&mp_reach);
        let body = build_update_with_attrs(&attr_bytes);
        let result = parse_update(&body, false);
        assert!(
            matches!(result, Err(UpdateParseError::TreatAsWithdraw)),
            "Expected TreatAsWithdraw for NextHop+MpReachNlri conflict (CODEC-05), got: {:?}",
            result
        );
    }

    // ─────────────────────────────────────────────────────────────────────
    // Tests: MP_REACH_NLRI / MP_UNREACH_NLRI encoding (Plan 02)
    // ─────────────────────────────────────────────────────────────────────

    #[test]
    fn encode_mp_reach_nlri_16byte_nexthop() {
        // MpReachNlri with next_hop_link_local=None → 16-byte next-hop form
        let global: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let nlri_net: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let attr = PathAttribute::MpReachNlri {
            afi: 2,
            safi: 1,
            next_hop_global: global,
            next_hop_link_local: None,
            nlri: vec![nlri_net],
        };
        let encoded = encode_attribute(&attr);
        // flags byte must be OPTIONAL (0x80), type byte must be 14
        assert!(!encoded.is_empty(), "encoded MpReachNlri must not be empty");
        assert_eq!(
            encoded[0], 0x80,
            "flags must be OPTIONAL (0x80) per RFC 4760 §3 — MP_REACH is non-transitive"
        );
        assert_eq!(encoded[1], attr_type::MP_REACH_NLRI, "type must be 14");
        // value layout: AFI(2) + SAFI(1) + nhlen(1) + nh_bytes(nhlen) + SNPA(1) + NLRI
        // header is 3 bytes (flags, type, len); value starts at byte 3
        let value_start = 3;
        let nh_len_offset = value_start + 3; // after AFI(2) + SAFI(1)
        assert_eq!(
            encoded[nh_len_offset], 16u8,
            "next-hop length must be 16 for link-local=None"
        );
        // The global address bytes must appear
        let nh_start = nh_len_offset + 1;
        assert_eq!(&encoded[nh_start..nh_start + 16], &global.octets());
    }

    #[test]
    fn encode_mp_reach_nlri_32byte_nexthop() {
        // MpReachNlri with next_hop_link_local=Some(fe80::1) → 32-byte next-hop form
        let global: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let ll: Ipv6Addr = "fe80::1".parse().unwrap();
        let nlri_net: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let attr = PathAttribute::MpReachNlri {
            afi: 2,
            safi: 1,
            next_hop_global: global,
            next_hop_link_local: Some(ll),
            nlri: vec![nlri_net],
        };
        let encoded = encode_attribute(&attr);
        assert!(!encoded.is_empty(), "encoded MpReachNlri must not be empty");
        assert_eq!(
            encoded[0], 0x80,
            "flags must be OPTIONAL (0x80) per RFC 4760 §3 — MP_REACH is non-transitive"
        );
        assert_eq!(encoded[1], attr_type::MP_REACH_NLRI, "type must be 14");
        let value_start = 3;
        let nh_len_offset = value_start + 3; // after AFI(2) + SAFI(1)
        assert_eq!(
            encoded[nh_len_offset], 32u8,
            "next-hop length must be 32 when link-local present"
        );
        let nh_start = nh_len_offset + 1;
        assert_eq!(
            &encoded[nh_start..nh_start + 16],
            &global.octets(),
            "global address must be first 16 bytes"
        );
        assert_eq!(
            &encoded[nh_start + 16..nh_start + 32],
            &ll.octets(),
            "link-local must be next 16 bytes"
        );
    }

    #[test]
    fn mp_reach_nlri_round_trip() {
        // Build a ParsedUpdate with MpReachNlri, encode, then parse — must be identical
        let global: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let ll: Ipv6Addr = "fe80::1".parse().unwrap();
        let nlri_net: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::MpReachNlri {
                afi: 2,
                safi: 1,
                next_hop_global: global,
                next_hop_link_local: Some(ll),
                nlri: vec![nlri_net],
            }],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip must parse successfully");
        assert_eq!(parsed.attributes.len(), 1, "must have exactly 1 attribute");
        assert_eq!(
            parsed.attributes[0], original.attributes[0],
            "MpReachNlri must survive round-trip unchanged"
        );
    }

    #[test]
    fn encode_mp_unreach_nlri() {
        // MpUnreachNlri with two prefixes → correct flags, type, AFI, SAFI bytes
        let p1: Ipv6Network = "2001:db8:1::/48".parse().unwrap();
        let p2: Ipv6Network = "2001:db8:2::/48".parse().unwrap();
        let attr = PathAttribute::MpUnreachNlri {
            afi: 2,
            safi: 1,
            withdrawn: vec![p1, p2],
        };
        let encoded = encode_attribute(&attr);
        assert!(
            !encoded.is_empty(),
            "encoded MpUnreachNlri must not be empty"
        );
        assert_eq!(
            encoded[0], 0x80,
            "flags must be OPTIONAL (0x80) per RFC 4760 §4 — MP_UNREACH is non-transitive"
        );
        assert_eq!(encoded[1], attr_type::MP_UNREACH_NLRI, "type must be 15");
        // value: AFI(2) + SAFI(1) + withdrawn bytes
        let value_start = 3; // flags(1) + type(1) + len(1) for small values
        assert_eq!(encoded[value_start], 0x00, "AFI high byte must be 0x00");
        assert_eq!(
            encoded[value_start + 1],
            0x02,
            "AFI low byte must be 0x02 (IPv6)"
        );
        assert_eq!(
            encoded[value_start + 2],
            0x01,
            "SAFI must be 0x01 (unicast)"
        );
    }

    #[test]
    fn mp_unreach_nlri_round_trip() {
        // Build a ParsedUpdate with MpUnreachNlri, encode, then parse — must be identical
        let p1: Ipv6Network = "2001:db8:1::/48".parse().unwrap();
        let p2: Ipv6Network = "2001:db8:2::/48".parse().unwrap();
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![PathAttribute::MpUnreachNlri {
                afi: 2,
                safi: 1,
                withdrawn: vec![p1, p2],
            }],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip must parse successfully");
        assert_eq!(parsed.attributes.len(), 1, "must have exactly 1 attribute");
        assert_eq!(
            parsed.attributes[0], original.attributes[0],
            "MpUnreachNlri must survive round-trip unchanged"
        );
    }

    #[test]
    fn no_type3_nexthop_in_ipv6_update() {
        // IPv6 UPDATE with MpReachNlri must NOT contain type-3 NEXT_HOP attribute
        let global: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let nlri_net: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let update = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::MpReachNlri {
                    afi: 2,
                    safi: 1,
                    next_hop_global: global,
                    next_hop_link_local: None,
                    nlri: vec![nlri_net],
                },
            ],
            nlri: vec![],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&update);
        // The UPDATE body starts with: withdrawn_len(2) + attr_len(2) + attr_bytes + nlri
        // We need to scan the attr_bytes section for type-code 3
        let withdrawn_len = u16::from_be_bytes([encoded[0], encoded[1]]) as usize;
        let attr_len =
            u16::from_be_bytes([encoded[2 + withdrawn_len], encoded[3 + withdrawn_len]]) as usize;
        let attr_start = 2 + withdrawn_len + 2;
        let attr_bytes = &encoded[attr_start..attr_start + attr_len];
        // Scan for type byte = 3 (NEXT_HOP) as an attribute type code
        // Walk TLV structure to find all type codes
        let mut cursor = 0;
        let mut found_type3 = false;
        while cursor < attr_bytes.len() {
            let flags = AttrFlags::from_bits_truncate(attr_bytes[cursor]);
            cursor += 1;
            if cursor >= attr_bytes.len() {
                break;
            }
            let type_code = attr_bytes[cursor];
            cursor += 1;
            let attr_len_field: usize = if flags.contains(AttrFlags::EXT_LEN) {
                if cursor + 2 > attr_bytes.len() {
                    break;
                }
                let len = u16::from_be_bytes([attr_bytes[cursor], attr_bytes[cursor + 1]]) as usize;
                cursor += 2;
                len
            } else {
                if cursor >= attr_bytes.len() {
                    break;
                }
                let len = attr_bytes[cursor] as usize;
                cursor += 1;
                len
            };
            if type_code == attr_type::NEXT_HOP {
                found_type3 = true;
            }
            cursor += attr_len_field;
        }
        assert!(
            !found_type3,
            "Type-3 NEXT_HOP must not appear in encoded IPv6 UPDATE"
        );
    }

    // Test 13: round-trip encode/parse
    // ─────────────────────────────────────────────────────────────────────
    #[test]
    fn encode_update_round_trip() {
        let nh: Ipv4Addr = "10.0.0.1".parse().unwrap();
        let original = ParsedUpdate {
            withdrawn: vec![],
            attributes: vec![
                PathAttribute::Origin(Origin::Igp),
                PathAttribute::AsPath(AsPath(vec![AsPathSegment::Sequence(vec![65001])])),
                PathAttribute::NextHop(nh),
            ],
            nlri: vec!["192.168.1.0/24".parse::<Ipv4Network>().unwrap()],
            nlri_add_path: vec![],
            withdrawn_add_path: vec![],
        };
        let encoded = encode_update(&original);
        let parsed = parse_update(&encoded, false).expect("round-trip should parse");
        assert_eq!(parsed.withdrawn, original.withdrawn);
        assert_eq!(parsed.nlri, original.nlri);
        assert_eq!(parsed.attributes.len(), original.attributes.len());
        assert_eq!(parsed.attributes[0], original.attributes[0]);
        assert_eq!(parsed.attributes[1], original.attributes[1]);
        assert_eq!(parsed.attributes[2], original.attributes[2]);
    }

    // ─────────────────────────────────────────────────────────────────────
    // RFC 7911 Add-Path NLRI decoder tests
    // ─────────────────────────────────────────────────────────────────────

    #[test]
    fn add_path_nlri_single_entry_ipv4() {
        // path_id=1, prefix_len=24, addr=10.0.0.0
        let data = [
            0x00, 0x00, 0x00, 0x01, // path_id = 1
            24u8, // prefix_len = 24
            10, 0, 0, // 3 addr bytes for /24
        ];
        let result = parse_nlri_list_with_path_id(&data).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0, 1u32);
        assert_eq!(result[0].1, "10.0.0.0/24".parse::<Ipv4Network>().unwrap());
    }

    #[test]
    fn add_path_nlri_multiple_entries() {
        // Two entries: (path_id=1, /24 10.0.0.0) and (path_id=2, /16 192.168.0.0)
        let mut data = Vec::new();
        // Entry 1
        data.extend_from_slice(&1u32.to_be_bytes());
        data.push(24);
        data.extend_from_slice(&[10, 0, 0]);
        // Entry 2
        data.extend_from_slice(&2u32.to_be_bytes());
        data.push(16);
        data.extend_from_slice(&[192, 168]);
        let result = parse_nlri_list_with_path_id(&data).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].0, 1u32);
        assert_eq!(result[0].1, "10.0.0.0/24".parse::<Ipv4Network>().unwrap());
        assert_eq!(result[1].0, 2u32);
        assert_eq!(
            result[1].1,
            "192.168.0.0/16".parse::<Ipv4Network>().unwrap()
        );
    }

    #[test]
    fn add_path_nlri_truncated_returns_treat_as_withdraw() {
        // Only 4 bytes (path_id) — truncated before prefix_len
        let data = [0x00, 0x00, 0x00, 0x01];
        assert_eq!(
            parse_nlri_list_with_path_id(&data),
            Err(UpdateParseError::TreatAsWithdraw)
        );
    }

    #[test]
    fn add_path_nlri_v6_single_entry() {
        // path_id=5, prefix_len=64, addr=2001:db8::
        let mut data = Vec::new();
        data.extend_from_slice(&5u32.to_be_bytes()); // path_id=5
        data.push(64u8); // prefix_len=64
                         // 8 bytes for /64 prefix (2001:db8::)
        data.extend_from_slice(&[0x20, 0x01, 0x0d, 0xb8, 0x00, 0x00, 0x00, 0x00]);
        let result = parse_nlri_list_v6_with_path_id(&data).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].0, 5u32);
        assert_eq!(result[0].1, "2001:db8::/64".parse::<Ipv6Network>().unwrap());
    }

    #[test]
    fn add_path_parse_update_add_path_populates_nlri_add_path() {
        // Build an UPDATE body with no withdrawals, no attrs, NLRI with path_id=7, /24 10.0.1.0
        let mut body = Vec::new();
        // withdrawn_len = 0
        body.extend_from_slice(&0u16.to_be_bytes());
        // attr_len = 0
        body.extend_from_slice(&0u16.to_be_bytes());
        // NLRI: path_id=7, /24 10.0.1.0
        body.extend_from_slice(&7u32.to_be_bytes());
        body.push(24u8);
        body.extend_from_slice(&[10, 0, 1]);

        let result = parse_update_add_path(&body, false).unwrap();
        assert!(
            result.nlri.is_empty(),
            "nlri must be empty for Add-Path parse"
        );
        assert!(result.withdrawn.is_empty());
        assert_eq!(result.nlri_add_path.len(), 1);
        assert_eq!(result.nlri_add_path[0].0, 7u32);
        assert_eq!(
            result.nlri_add_path[0].1,
            "10.0.1.0/24".parse::<Ipv4Network>().unwrap()
        );
    }

    #[test]
    fn add_path_parse_update_non_add_path_has_empty_add_path_fields() {
        // parse_update (non-Add-Path) should have empty nlri_add_path and withdrawn_add_path
        let nh: Ipv4Addr = "10.0.0.1".parse().unwrap();
        let attrs = [
            origin_attr(0),
            as_path_attr_seq(&[65001]),
            next_hop_attr(nh),
        ];
        let prefix = nlri_prefix(24, "192.168.1.0".parse().unwrap());
        let body = build_update_body(
            &attrs.iter().map(|a| a.as_slice()).collect::<Vec<_>>(),
            &[&prefix],
        );
        let parsed = parse_update(&body, false).unwrap();
        assert!(
            parsed.nlri_add_path.is_empty(),
            "nlri_add_path must be empty for non-Add-Path parse"
        );
        assert!(
            parsed.withdrawn_add_path.is_empty(),
            "withdrawn_add_path must be empty for non-Add-Path parse"
        );
        assert_eq!(
            parsed.nlri.len(),
            1,
            "nlri must still be populated for non-Add-Path parse"
        );
    }

    // ─── Add-Path encoder tests (RFC 7911) ────────────────────────────────

    #[test]
    fn encode_nlri_with_path_id_basic() {
        // path_id=1, 10.0.0.0/24 → [0,0,0,1, 24, 10,0,0]
        let net: Ipv4Network = "10.0.0.0/24".parse().unwrap();
        let encoded = encode_nlri_with_path_id(1, &net);
        assert_eq!(encoded, vec![0, 0, 0, 1, 24, 10, 0, 0]);
    }

    #[test]
    fn encode_nlri_with_path_id_default_route() {
        // path_id=0xFFFF, 0.0.0.0/0 → [0,0,0xFF,0xFF, 0]
        let net: Ipv4Network = "0.0.0.0/0".parse().unwrap();
        let encoded = encode_nlri_with_path_id(0xFFFF, &net);
        assert_eq!(encoded, vec![0, 0, 0xFF, 0xFF, 0]);
    }

    #[test]
    fn encode_nlri_with_path_id_host_route() {
        // path_id=42, 192.168.1.1/32 → [0,0,0,42, 32, 192,168,1,1]
        let net: Ipv4Network = "192.168.1.1/32".parse().unwrap();
        let encoded = encode_nlri_with_path_id(42, &net);
        assert_eq!(encoded, vec![0, 0, 0, 42, 32, 192, 168, 1, 1]);
    }

    #[test]
    fn encode_nlri_with_path_id_round_trips_with_decoder() {
        let net: Ipv4Network = "10.1.2.0/24".parse().unwrap();
        let path_id = 7u32;
        let encoded = encode_nlri_with_path_id(path_id, &net);
        let decoded = parse_nlri_list_with_path_id(&encoded).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].0, path_id);
        assert_eq!(decoded[0].1, net);
    }

    #[test]
    fn encode_nlri_with_path_id_multiple_round_trips() {
        let nets: Vec<(u32, Ipv4Network)> = vec![
            (1, "10.0.0.0/8".parse().unwrap()),
            (2, "192.168.0.0/16".parse().unwrap()),
            (100, "172.16.0.0/12".parse().unwrap()),
        ];
        let mut encoded = Vec::new();
        for (pid, net) in &nets {
            encoded.extend(encode_nlri_with_path_id(*pid, net));
        }
        let decoded = parse_nlri_list_with_path_id(&encoded).unwrap();
        assert_eq!(decoded.len(), nets.len());
        for (i, (pid, net)) in nets.iter().enumerate() {
            assert_eq!(decoded[i].0, *pid);
            assert_eq!(decoded[i].1, *net);
        }
    }

    #[test]
    fn encode_nlri_v6_with_path_id_basic() {
        // path_id=5, 2001:db8::/32
        let net: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let encoded = encode_nlri_v6_with_path_id(5, &net);
        // First 4 bytes = path_id=5
        assert_eq!(&encoded[..4], &[0, 0, 0, 5]);
        // 5th byte = prefix_len=32
        assert_eq!(encoded[4], 32);
        // Next 4 bytes = 2001:db8 (first 4 bytes of address, since /32)
        assert_eq!(&encoded[5..9], &[0x20, 0x01, 0x0d, 0xb8]);
        assert_eq!(encoded.len(), 9); // 4 (path_id) + 1 (prefix_len) + 4 (4 addr bytes for /32)
    }

    #[test]
    fn encode_nlri_v6_with_path_id_round_trips() {
        let net: Ipv6Network = "2001:db8::/32".parse().unwrap();
        let path_id = 99u32;
        let encoded = encode_nlri_v6_with_path_id(path_id, &net);
        let decoded = parse_nlri_list_v6_with_path_id(&encoded).unwrap();
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].0, path_id);
        assert_eq!(decoded[0].1, net);
    }

    #[test]
    fn encode_update_add_path_single_nlri() {
        // Encode a single Add-Path NLRI and verify it can be re-parsed
        let net: Ipv4Network = "10.0.0.0/24".parse().unwrap();
        let attrs = vec![
            PathAttribute::Origin(crate::bgp::attributes::Origin::Igp),
            PathAttribute::AsPath(AsPath(vec![])),
            PathAttribute::NextHop("10.0.0.1".parse().unwrap()),
        ];
        let routes = vec![(1u32, net, attrs)];
        let buf = encode_update_add_path(&routes, &[]);
        // Decode as Add-Path UPDATE: must produce nlri_add_path with (1, 10.0.0.0/24)
        let parsed = parse_update_add_path(&buf, false).unwrap();
        assert_eq!(parsed.nlri_add_path.len(), 1, "must have one NLRI entry");
        assert_eq!(parsed.nlri_add_path[0].0, 1u32, "path_id must be 1");
        assert_eq!(parsed.nlri_add_path[0].1, net);
    }

    #[test]
    fn encode_update_add_path_withdrawn() {
        // Encode a withdrawal with path_id
        let net: Ipv4Network = "10.0.0.0/24".parse().unwrap();
        let withdrawn = vec![(1u32, net)];
        let buf = encode_update_add_path(&[], &withdrawn);
        let parsed = parse_update_add_path(&buf, false).unwrap();
        assert_eq!(
            parsed.withdrawn_add_path.len(),
            1,
            "must have one withdrawn entry"
        );
        assert_eq!(parsed.withdrawn_add_path[0].0, 1u32);
        assert_eq!(parsed.withdrawn_add_path[0].1, net);
    }
}
