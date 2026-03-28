use crate::config::types::BgpRole;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq)]
pub enum Capability {
    MultiprotocolExtensions {
        afi: u16,
        safi: u8,
    }, // RFC 4760, code 1
    FourOctetAsn(u32), // RFC 6793, code 65
    RouteRefresh,      // RFC 2918, code 2
    /// RFC 4724 Graceful Restart capability (code 64).
    /// restart_state = R bit (peer is restarting); notification = N bit (RFC 8538 Hard Reset support);
    /// afis = (AFI, SAFI, forwarding_preserved).
    GracefulRestart {
        restart_time: u16,
        restart_state: bool,
        notification: bool,
        afis: Vec<(u16, u8, bool)>,
    },
    /// RFC 7313 Enhanced Route Refresh capability (code 70), zero-length value.
    EnhancedRouteRefresh,
    /// RFC 9234 BGP Role capability (code 9), 1-byte value: 0=Provider, 1=RS, 2=RS-Client, 3=Customer, 4=Peer.
    BgpRole(BgpRole),
    /// RFC 7911 Add-Path capability (code 69).
    /// entries: Vec of (AFI, SAFI, send_receive) where send_receive: 1=receive, 2=send, 3=both.
    AddPath {
        entries: Vec<(u16, u8, u8)>,
    },
    // Unknown codes are silently skipped -- not stored
}

#[derive(Debug, Error)]
pub enum CapabilityError {
    #[error("truncated capability data")]
    Truncated,
}

/// Parse capabilities from the Optional Parameters section of an OPEN message.
/// RFC 5492 §4: unknown capability codes MUST be silently ignored.
pub fn parse_capabilities(mut data: &[u8]) -> Result<Vec<Capability>, CapabilityError> {
    let mut caps = Vec::new();
    while !data.is_empty() {
        // Each optional parameter: 1-byte type, 1-byte length, N-byte value
        // We expect type=2 (Capabilities) wrapping: code(1) + len(1) + value(N)
        let param_type = *data.first().ok_or(CapabilityError::Truncated)?;
        let param_len = *data.get(1).ok_or(CapabilityError::Truncated)? as usize;
        if data.len() < 2 + param_len {
            return Err(CapabilityError::Truncated);
        }
        let param_value = &data[2..2 + param_len];
        if param_type == 2 {
            // Parse inner capabilities TLVs
            let mut cap_data = param_value;
            while !cap_data.is_empty() {
                let code = *cap_data.first().ok_or(CapabilityError::Truncated)?;
                let cap_len = *cap_data.get(1).ok_or(CapabilityError::Truncated)? as usize;
                if cap_data.len() < 2 + cap_len {
                    return Err(CapabilityError::Truncated);
                }
                let cap_value = &cap_data[2..2 + cap_len];
                match code {
                    1 => {
                        // RFC 4760: AFI (2 bytes) + Reserved (1 byte) + SAFI (1 byte)
                        if cap_len == 4 {
                            let afi = u16::from_be_bytes([cap_value[0], cap_value[1]]);
                            let safi = cap_value[3];
                            caps.push(Capability::MultiprotocolExtensions { afi, safi });
                        }
                    }
                    2 => caps.push(Capability::RouteRefresh),
                    64 => {
                        // RFC 4724: 2-byte flags_and_time, then 4-byte AFI tuples
                        if cap_len >= 2 {
                            let flags_and_time = u16::from_be_bytes([cap_value[0], cap_value[1]]);
                            let restart_state = (flags_and_time & 0x8000) != 0;
                            let notification = (flags_and_time & 0x4000) != 0; // RFC 8538 N bit
                            let restart_time = flags_and_time & 0x0FFF;
                            let mut afis = Vec::new();
                            let mut i = 2usize;
                            while i + 3 <= cap_len {
                                let afi = u16::from_be_bytes([cap_value[i], cap_value[i + 1]]);
                                let safi = cap_value[i + 2];
                                let forwarding = (cap_value[i + 3] & 0x80) != 0;
                                afis.push((afi, safi, forwarding));
                                i += 4;
                            }
                            caps.push(Capability::GracefulRestart {
                                restart_time,
                                restart_state,
                                notification,
                                afis,
                            });
                        }
                    }
                    65 => {
                        if cap_len == 4 {
                            let asn = u32::from_be_bytes(cap_value.try_into().unwrap());
                            caps.push(Capability::FourOctetAsn(asn));
                        }
                    }
                    69 => {
                        // RFC 7911: Add-Path capability (code 69)
                        // Value is N*4 bytes: AFI(2) + SAFI(1) + send_receive(1) per entry
                        if cap_len.is_multiple_of(4) && cap_len > 0 {
                            let mut entries = Vec::new();
                            let mut i = 0;
                            while i + 3 < cap_len {
                                let afi = u16::from_be_bytes([cap_value[i], cap_value[i + 1]]);
                                let safi = cap_value[i + 2];
                                let dir = cap_value[i + 3];
                                entries.push((afi, safi, dir));
                                i += 4;
                            }
                            caps.push(Capability::AddPath { entries });
                        }
                    }
                    9 => {
                        // RFC 9234: BGP Role capability, 1-byte value
                        if cap_len == 1 {
                            let role = match cap_value[0] {
                                0 => Some(BgpRole::Provider),
                                1 => Some(BgpRole::Rs),
                                2 => Some(BgpRole::RsClient),
                                3 => Some(BgpRole::Customer),
                                4 => Some(BgpRole::Peer),
                                _ => {
                                    tracing::debug!(
                                        value = cap_value[0],
                                        "ignoring unknown BGP Role value"
                                    );
                                    None
                                }
                            };
                            if let Some(r) = role {
                                caps.push(Capability::BgpRole(r));
                            }
                        }
                    }
                    70 => {
                        // RFC 7313: Enhanced Route Refresh, zero-length
                        caps.push(Capability::EnhancedRouteRefresh);
                    }
                    unknown => {
                        tracing::debug!(code = unknown, "ignoring unknown BGP capability");
                        // RFC 5492: MUST NOT send NOTIFICATION for unknown capabilities
                    }
                }
                cap_data = &cap_data[2 + cap_len..];
            }
        }
        data = &data[2 + param_len..];
    }
    Ok(caps)
}

/// Encode capabilities as Optional Parameters bytes for inclusion in OPEN message.
/// Format: param_type=2, param_len=N, then N bytes of capability TLVs.
pub fn encode_capabilities(caps: &[Capability]) -> Vec<u8> {
    let mut inner = Vec::new();
    for cap in caps {
        match cap {
            Capability::MultiprotocolExtensions { afi, safi } => {
                inner.push(1u8); // code
                inner.push(4u8); // length: AFI(2) + Reserved(1) + SAFI(1)
                inner.extend_from_slice(&afi.to_be_bytes());
                inner.push(0u8); // reserved
                inner.push(*safi);
            }
            Capability::FourOctetAsn(asn) => {
                inner.push(65u8);
                inner.push(4u8);
                inner.extend_from_slice(&asn.to_be_bytes());
            }
            Capability::RouteRefresh => {
                inner.push(2u8);
                inner.push(0u8);
            }
            Capability::GracefulRestart {
                restart_time,
                restart_state,
                notification,
                afis,
            } => {
                inner.push(64u8); // code
                let value_len = 2 + 4 * afis.len();
                inner.push(value_len as u8); // length
                let mut flags_and_time: u16 = restart_time & 0x0FFF;
                if *restart_state {
                    flags_and_time |= 0x8000;
                } // R bit
                if *notification {
                    flags_and_time |= 0x4000;
                } // N bit (RFC 8538)
                inner.extend_from_slice(&flags_and_time.to_be_bytes());
                for (afi, safi, forwarding) in afis {
                    inner.extend_from_slice(&afi.to_be_bytes());
                    inner.push(*safi);
                    inner.push(if *forwarding { 0x80 } else { 0x00 });
                }
            }
            Capability::EnhancedRouteRefresh => {
                inner.push(70u8);
                inner.push(0u8);
            }
            Capability::BgpRole(role) => {
                inner.push(9u8); // code
                inner.push(1u8); // length: 1 byte
                inner.push(*role as u8);
            }
            Capability::AddPath { entries } => {
                inner.push(69u8);
                inner.push((entries.len() * 4) as u8);
                for (afi, safi, dir) in entries {
                    inner.extend_from_slice(&afi.to_be_bytes());
                    inner.push(*safi);
                    inner.push(*dir);
                }
            }
        }
    }
    if inner.is_empty() {
        return vec![];
    }
    let mut out = vec![2u8, inner.len() as u8];
    out.extend(inner);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unknown_cap_silently_ignored() {
        // Optional param: type=2 (capabilities), len=8 (inner cap: code=99, len=6, data=[0;6])
        // Code 99 is truly unknown (we now parse 64, 70)
        let data = [
            2u8,  // param type = Capabilities
            8u8,  // param len = 8
            99u8, // cap code = truly unknown
            6u8,  // cap len = 6
            0, 0, 0, 0, 0, 0, // 6 bytes of data
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert!(
            result.is_empty(),
            "unknown capability should be silently ignored"
        );
    }

    #[test]
    fn test_four_octet_asn_parsed() {
        // Optional param: type=2 (capabilities), len=6 (inner cap: code=65, len=4, value=[0,0,253,233])
        // 65001 = 0x0000FDE9 = [0, 0, 253, 233]
        let data = [
            2u8,  // param type = Capabilities
            6u8,  // param len = 6
            65u8, // cap code = FourOctetAsn
            4u8,  // cap len = 4
            0, 0, 253, 233, // AS 65001
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert_eq!(result, vec![Capability::FourOctetAsn(65001)]);
    }

    #[test]
    fn test_encode_four_octet_asn() {
        // encode_capabilities(&[FourOctetAsn(65000)]) should produce [2, 6, 65, 4, 0, 0, 253, 232]
        // 65000 = 0x0000FDE8 = [0, 0, 253, 232]
        let result = encode_capabilities(&[Capability::FourOctetAsn(65000)]);
        assert_eq!(result, vec![2u8, 6, 65, 4, 0, 0, 253, 232]);
    }

    #[test]
    fn test_route_refresh_parsed() {
        // Optional param: type=2 (capabilities), len=2 (inner cap: code=2, len=0)
        let data = [
            2u8, // param type = Capabilities
            2u8, // param len = 2
            2u8, // cap code = RouteRefresh
            0u8, // cap len = 0
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert_eq!(result, vec![Capability::RouteRefresh]);
    }

    // ── Graceful Restart (code 64) tests ────────────────────────────────────

    #[test]
    fn test_gr_capability_parsed() {
        // param: type=2, len=8, inner: code=64, len=6, value=[0x00,0x78, 0x00,0x01,0x01,0x00]
        // flags_and_time=0x0078 => restart_state=false, restart_time=120
        // AFI tuple: afi=1, safi=1, forwarding=false (0x00)
        // data = [param_type(1), param_len(1), cap_code(1), cap_len(1), cap_value(6)] = 10 bytes
        let data = [
            2u8,  // param type
            8u8,  // param len = 8 (cap_code + cap_len + 6 bytes value = 8)
            64u8, // cap code = GracefulRestart
            6u8,  // cap len = 6
            0x00, 0x78, // flags_and_time: restart_time=120, no R bit
            0x00, 0x01, // AFI = 1 (IPv4)
            0x01, // SAFI = 1 (unicast)
            0x00, // forwarding_state flags = 0
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert_eq!(
            result,
            vec![Capability::GracefulRestart {
                restart_time: 120,
                restart_state: false,
                notification: false,
                afis: vec![(1, 1, false)],
            }]
        );
    }

    #[test]
    fn test_gr_capability_with_restart_bit() {
        // R bit set: 0x80, 0x78 => restart_state=true, restart_time=120
        let data = [
            2u8,  // param type
            8u8,  // param len = 8
            64u8, // cap code
            6u8,  // cap len
            0x80, 0x78, // R bit set, time=120
            0x00, 0x01, 0x01, 0x00,
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert_eq!(
            result,
            vec![Capability::GracefulRestart {
                restart_time: 120,
                restart_state: true,
                notification: false,
                afis: vec![(1, 1, false)],
            }]
        );
    }

    #[test]
    fn test_gr_capability_with_n_bit() {
        // N bit set: 0x40, 0x78 => notification=true, restart_time=120
        let data = [
            2u8, 8u8, 64u8, 6u8, 0x40, 0x78, // N bit set, time=120
            0x00, 0x01, 0x01, 0x00,
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert_eq!(
            result,
            vec![Capability::GracefulRestart {
                restart_time: 120,
                restart_state: false,
                notification: true,
                afis: vec![(1, 1, false)],
            }]
        );
    }

    #[test]
    fn test_gr_capability_encoded() {
        // encode GracefulRestart without N bit
        let cap = Capability::GracefulRestart {
            restart_time: 120,
            restart_state: false,
            notification: false,
            afis: vec![(1, 1, false)],
        };
        let result = encode_capabilities(&[cap]);
        assert_eq!(
            result,
            vec![2u8, 8, 64, 6, 0x00, 0x78, 0x00, 0x01, 0x01, 0x00]
        );
    }

    #[test]
    fn test_gr_capability_encoded_with_n_bit() {
        // encode GracefulRestart with N bit (RFC 8538 Hard Reset)
        let cap = Capability::GracefulRestart {
            restart_time: 120,
            restart_state: false,
            notification: true,
            afis: vec![(1, 1, false)],
        };
        let result = encode_capabilities(&[cap]);
        // N bit = 0x4000, time = 0x0078 → flags_and_time = 0x4078
        assert_eq!(
            result,
            vec![2u8, 8, 64, 6, 0x40, 0x78, 0x00, 0x01, 0x01, 0x00]
        );
    }

    #[test]
    fn test_enhanced_route_refresh_parsed() {
        // param: type=2, len=2, inner: code=70, len=0
        let data = [
            2u8,  // param type
            2u8,  // param len
            70u8, // cap code = EnhancedRouteRefresh
            0u8,  // cap len = 0
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert_eq!(result, vec![Capability::EnhancedRouteRefresh]);
    }

    #[test]
    fn test_enhanced_route_refresh_encoded() {
        // encode EnhancedRouteRefresh => [2, 2, 70, 0]
        let result = encode_capabilities(&[Capability::EnhancedRouteRefresh]);
        assert_eq!(result, vec![2u8, 2, 70, 0]);
    }

    // ── IPv6 GR multi-AFI round-trip test (CAP-02) ───────────────────────────

    #[test]
    fn gr_two_afi_tuples_encode_decode() {
        let caps = vec![Capability::GracefulRestart {
            restart_time: 120,
            restart_state: false,
            notification: true,
            afis: vec![(1, 1, false), (2, 1, false)],
        }];
        let encoded = encode_capabilities(&caps);
        let decoded = parse_capabilities(&encoded).unwrap();
        assert!(matches!(
            &decoded[0],
            Capability::GracefulRestart { afis, .. } if afis.len() == 2
                && afis.contains(&(1, 1, false))
                && afis.contains(&(2, 1, false))
        ));
    }

    // ── BGP Role capability (code 9) tests (RFC 9234) ────────────────────────

    #[test]
    fn bgp_role_provider_encodes_to_0() {
        // Capability::BgpRole(Provider) encodes as [2, 3, 9, 1, 0]
        // param_type=2, param_len=3, cap_code=9, cap_len=1, role=0
        let result = encode_capabilities(&[Capability::BgpRole(BgpRole::Provider)]);
        assert_eq!(result, vec![2u8, 3, 9, 1, 0]);
    }

    #[test]
    fn bgp_role_customer_encodes_to_3() {
        // Capability::BgpRole(Customer) encodes as [2, 3, 9, 1, 3]
        let result = encode_capabilities(&[Capability::BgpRole(BgpRole::Customer)]);
        assert_eq!(result, vec![2u8, 3, 9, 1, 3]);
    }

    #[test]
    fn bgp_role_all_values_round_trip() {
        let roles = [
            BgpRole::Provider,
            BgpRole::Rs,
            BgpRole::RsClient,
            BgpRole::Customer,
            BgpRole::Peer,
        ];
        for role in &roles {
            let encoded = encode_capabilities(&[Capability::BgpRole(*role)]);
            let decoded = parse_capabilities(&encoded).expect("should parse");
            assert_eq!(
                decoded,
                vec![Capability::BgpRole(*role)],
                "round-trip failed for {:?}",
                role
            );
        }
    }

    #[test]
    fn bgp_role_unknown_value_is_skipped() {
        // code=9, len=1, value=5 (unknown role)
        let data = [
            2u8, // param type = Capabilities
            3u8, // param len = 3
            9u8, // cap code = BgpRole
            1u8, // cap len = 1
            5u8, // unknown role value
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert!(
            result.is_empty(),
            "unknown role value should be silently skipped"
        );
    }

    #[test]
    fn bgp_role_rs_encodes_to_1() {
        let result = encode_capabilities(&[Capability::BgpRole(BgpRole::Rs)]);
        assert_eq!(result, vec![2u8, 3, 9, 1, 1]);
    }

    #[test]
    fn bgp_role_rs_client_encodes_to_2() {
        let result = encode_capabilities(&[Capability::BgpRole(BgpRole::RsClient)]);
        assert_eq!(result, vec![2u8, 3, 9, 1, 2]);
    }

    #[test]
    fn bgp_role_peer_encodes_to_4() {
        let result = encode_capabilities(&[Capability::BgpRole(BgpRole::Peer)]);
        assert_eq!(result, vec![2u8, 3, 9, 1, 4]);
    }

    // ── Add-Path capability (RFC 7911 code 69) tests ─────────────────────────

    #[test]
    fn add_path_single_entry_round_trips() {
        // IPv4 unicast send+receive (AFI=1, SAFI=1, dir=3)
        let caps = vec![Capability::AddPath {
            entries: vec![(1u16, 1u8, 3u8)],
        }];
        let encoded = encode_capabilities(&caps);
        let decoded = parse_capabilities(&encoded).unwrap();
        assert_eq!(decoded, caps, "AddPath single entry round-trip failed");
    }

    #[test]
    fn add_path_two_entries_round_trip() {
        // IPv4 both (dir=3) + IPv6 receive (dir=1)
        let caps = vec![Capability::AddPath {
            entries: vec![(1u16, 1u8, 3u8), (2u16, 1u8, 1u8)],
        }];
        let encoded = encode_capabilities(&caps);
        let decoded = parse_capabilities(&encoded).unwrap();
        assert_eq!(decoded, caps, "AddPath two entries round-trip failed");
    }

    #[test]
    fn add_path_code69_non_divisible_by_4_is_skipped() {
        // cap_len=5 is not divisible by 4 — should be silently skipped
        let data = [
            2u8,  // param type = Capabilities
            7u8,  // param len = 7 (code=1 + len=1 + data=5)
            69u8, // cap code = AddPath
            5u8,  // cap len = 5 (not divisible by 4 — malformed)
            0, 1, 1, 3, 99, // 5 bytes of malformed data
        ];
        let result = parse_capabilities(&data).unwrap();
        assert!(
            result.is_empty(),
            "malformed Add-Path cap (non-div-by-4 len) should be silently skipped"
        );
    }

    #[test]
    fn add_path_encode_ipv4_send_only() {
        // AFI=1, SAFI=1, dir=2 (send only)
        // Expected: param_type=2, param_len=6, cap_code=69, cap_len=4, [0,1, 1, 2]
        let caps = vec![Capability::AddPath {
            entries: vec![(1u16, 1u8, 2u8)],
        }];
        let encoded = encode_capabilities(&caps);
        assert_eq!(encoded, vec![2u8, 6, 69, 4, 0, 1, 1, 2]);
    }

    // ── Hard Reset (RFC 8538 N bit) tests ────────────────────────────────────

    #[test]
    fn test_gr_with_r_and_n_bits() {
        // Both R bit and N bit set: 0xC0, 0x78
        let data = [
            2u8, 8u8, 64u8, 6u8, 0xC0, 0x78, // R+N bits set, time=120
            0x00, 0x01, 0x01, 0x80, // forwarding preserved
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert_eq!(
            result,
            vec![Capability::GracefulRestart {
                restart_time: 120,
                restart_state: true,
                notification: true,
                afis: vec![(1, 1, true)],
            }]
        );
    }
}
