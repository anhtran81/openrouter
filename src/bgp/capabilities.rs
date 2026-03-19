use thiserror::Error;

#[derive(Debug, Clone, PartialEq)]
pub enum Capability {
    MultiprotocolExtensions { afi: u16, safi: u8 }, // RFC 4760, code 1
    FourOctetAsn(u32), // RFC 6793, code 65
    RouteRefresh,      // RFC 2918, code 2
    // Unknown codes are silently skipped — not stored
}

#[derive(Debug, Error)]
pub enum CapabilityError {
    #[error("truncated capability data")]
    Truncated,
}

/// Parse capabilities from the Optional Parameters section of an OPEN message.
/// RFC 5492 §4: unknown capability codes MUST be silently ignored.
/// Only code 65 (4-byte ASN) and code 2 (Route Refresh) are extracted.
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
                    65 => {
                        if cap_len == 4 {
                            let asn = u32::from_be_bytes(cap_value.try_into().unwrap());
                            caps.push(Capability::FourOctetAsn(asn));
                        }
                    }
                    2 => caps.push(Capability::RouteRefresh),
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
                inner.push(1u8);   // code
                inner.push(4u8);   // length: AFI(2) + Reserved(1) + SAFI(1)
                inner.extend_from_slice(&afi.to_be_bytes());
                inner.push(0u8);   // reserved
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
        // Optional param: type=2 (capabilities), len=8 (inner cap: code=64, len=6, data=[0;6])
        let data = [
            2u8,  // param type = Capabilities
            8u8,  // param len = 8
            64u8, // cap code = Graceful Restart (unknown to us)
            6u8,  // cap len = 6
            0, 0, 0, 0, 0, 0, // 6 bytes of data
        ];
        let result = parse_capabilities(&data).expect("should not error");
        assert!(result.is_empty(), "unknown capability should be silently ignored");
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
}
