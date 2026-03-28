use bytes::{BufMut, BytesMut};
use std::net::{Ipv4Addr, Ipv6Addr};
use tokio_util::codec::{Decoder, Encoder};

/// RFC 8210 §5 — RTR Protocol Data Units.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RtrPdu {
    /// Type 2: Client requests a full reset of the VRP table.
    ResetQuery,
    /// Type 1: Client requests incremental update since last serial.
    SerialQuery { session_id: u16, serial: u32 },
    /// Type 3: Cache acknowledges query; begins sending VRP data.
    CacheResponse { session_id: u16 },
    /// Type 4: Announce or withdraw an IPv4 VRP.
    Ipv4Prefix {
        flags: u8,
        prefix_len: u8,
        max_len: u8,
        prefix: Ipv4Addr,
        asn: u32,
    },
    /// Type 6: Announce or withdraw an IPv6 VRP.
    Ipv6Prefix {
        flags: u8,
        prefix_len: u8,
        max_len: u8,
        prefix: Ipv6Addr,
        asn: u32,
    },
    /// Type 7: End-of-Data marker with serial and interval settings.
    EndOfData {
        session_id: u16,
        serial: u32,
        refresh_interval: u32,
        retry_interval: u32,
        expire_interval: u32,
    },
    /// Type 8: Cache signals it has no incremental data; client should reset.
    CacheReset,
    /// Type 10: Error report from cache or client.
    ErrorReport {
        error_code: u16,
        pdu_data: Vec<u8>,
        message: String,
    },
}

/// Flag byte values for Prefix PDUs (RFC 8210 §5.6).
pub(crate) const FLAG_ANNOUNCE: u8 = 0x01;
#[allow(dead_code)]
pub(crate) const FLAG_WITHDRAW: u8 = 0x00;

/// RTR codec wrapping a TCP stream via tokio_util Framed.
pub(crate) struct RtrCodec {
    pub version: u8,
}

impl RtrCodec {
    pub(crate) fn new(version: u8) -> Self {
        RtrCodec { version }
    }
}

impl Decoder for RtrCodec {
    type Item = RtrPdu;
    type Error = std::io::Error;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        // All RTR PDUs share an 8-byte header:
        // [version(1), type(1), session_id_or_reserved(2), length(4)]
        if src.len() < 8 {
            return Ok(None);
        }

        let length = u32::from_be_bytes([src[4], src[5], src[6], src[7]]) as usize;

        // Guard against malformed length (minimum is 8 bytes for header-only PDUs)
        if length < 8 {
            // Skip this malformed PDU by draining the header.
            // We cannot know the real end, so drain 8 bytes and return None.
            src.advance(8);
            return Ok(None);
        }

        if src.len() < length {
            // Not enough data yet — reserve space for the rest of the PDU.
            src.reserve(length - src.len());
            return Ok(None);
        }

        // Consume exactly `length` bytes.
        let pdu = src.split_to(length);

        // let _version = pdu[0]; // RTR version (0 or 1)
        let pdu_type = pdu[1];
        let field2 = u16::from_be_bytes([pdu[2], pdu[3]]); // session_id or reserved

        match pdu_type {
            // Type 3: CacheResponse
            3 => Ok(Some(RtrPdu::CacheResponse { session_id: field2 })),

            // Type 4: IPv4Prefix — length=20 (RFC 8210 §5.6)
            4 => {
                if pdu.len() < 20 {
                    tracing::warn!("RTR IPv4Prefix PDU too short: {} bytes", pdu.len());
                    return Ok(None);
                }
                let flags = pdu[8];
                let prefix_len = pdu[9];
                let max_len = pdu[10];
                // pdu[11] is zero (padding)
                let prefix = Ipv4Addr::from([pdu[12], pdu[13], pdu[14], pdu[15]]);
                let asn = u32::from_be_bytes([pdu[16], pdu[17], pdu[18], pdu[19]]);
                Ok(Some(RtrPdu::Ipv4Prefix {
                    flags,
                    prefix_len,
                    max_len,
                    prefix,
                    asn,
                }))
            }

            // Type 6: IPv6Prefix — length=32 (RFC 8210 §5.7)
            6 => {
                if pdu.len() < 32 {
                    tracing::warn!("RTR IPv6Prefix PDU too short: {} bytes", pdu.len());
                    return Ok(None);
                }
                let flags = pdu[8];
                let prefix_len = pdu[9];
                let max_len = pdu[10];
                // pdu[11] is zero (padding)
                let prefix_bytes: [u8; 16] = pdu[12..28].try_into().expect("slice is 16 bytes");
                let prefix = Ipv6Addr::from(prefix_bytes);
                let asn = u32::from_be_bytes([pdu[28], pdu[29], pdu[30], pdu[31]]);
                Ok(Some(RtrPdu::Ipv6Prefix {
                    flags,
                    prefix_len,
                    max_len,
                    prefix,
                    asn,
                }))
            }

            // Type 7: EndOfData (RFC 8210 §5.8)
            // RTR v1 (length=24): header(8) + serial(4) + refresh(4) + retry(4) + expire(4)
            // RTR v0 (length=12): header(8) + serial(4); intervals default to RFC 8210 §6 values
            7 => {
                if pdu.len() < 12 {
                    tracing::warn!("RTR EndOfData PDU too short: {} bytes", pdu.len());
                    return Ok(None);
                }
                let serial = u32::from_be_bytes([pdu[8], pdu[9], pdu[10], pdu[11]]);
                let (refresh_interval, retry_interval, expire_interval) = if pdu.len() >= 24 {
                    // RTR v1: full interval fields
                    let refresh = u32::from_be_bytes([pdu[12], pdu[13], pdu[14], pdu[15]]);
                    let retry = u32::from_be_bytes([pdu[16], pdu[17], pdu[18], pdu[19]]);
                    let expire = u32::from_be_bytes([pdu[20], pdu[21], pdu[22], pdu[23]]);
                    (refresh, retry, expire)
                } else {
                    // RTR v0: no interval fields — use RFC 8210 §6 default values
                    (3600, 600, 7200)
                };
                Ok(Some(RtrPdu::EndOfData {
                    session_id: field2,
                    serial,
                    refresh_interval,
                    retry_interval,
                    expire_interval,
                }))
            }

            // Type 8: CacheReset — no extra fields
            8 => Ok(Some(RtrPdu::CacheReset)),

            // Type 10: ErrorReport (RFC 8210 §5.10)
            10 => {
                if pdu.len() < 12 {
                    tracing::warn!("RTR ErrorReport PDU too short: {} bytes", pdu.len());
                    return Ok(None);
                }
                let error_code = field2;
                let encapsulated_len =
                    u32::from_be_bytes([pdu[8], pdu[9], pdu[10], pdu[11]]) as usize;
                let mut pos = 12;
                let pdu_data = if encapsulated_len > 0 && pos + encapsulated_len <= pdu.len() {
                    let d = pdu[pos..pos + encapsulated_len].to_vec();
                    pos += encapsulated_len;
                    d
                } else {
                    pos += encapsulated_len.min(pdu.len().saturating_sub(pos));
                    vec![]
                };
                // Error text length (4 bytes)
                let message = if pos + 4 <= pdu.len() {
                    let text_len =
                        u32::from_be_bytes([pdu[pos], pdu[pos + 1], pdu[pos + 2], pdu[pos + 3]])
                            as usize;
                    pos += 4;
                    if pos + text_len <= pdu.len() {
                        String::from_utf8_lossy(&pdu[pos..pos + text_len]).into_owned()
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };
                Ok(Some(RtrPdu::ErrorReport {
                    error_code,
                    pdu_data,
                    message,
                }))
            }

            // Unknown PDU type — log and skip (do not error out)
            _ => {
                tracing::warn!(
                    "RTR unknown PDU type {}: skipping {} bytes",
                    pdu_type,
                    length
                );
                Ok(None)
            }
        }
    }
}

impl Encoder<RtrPdu> for RtrCodec {
    type Error = std::io::Error;

    fn encode(&mut self, item: RtrPdu, dst: &mut BytesMut) -> Result<(), Self::Error> {
        match item {
            // Type 2: ResetQuery — 8 bytes: version, type=2, reserved=0, length=8
            RtrPdu::ResetQuery => {
                dst.reserve(8);
                dst.put_u8(self.version);
                dst.put_u8(2); // PDU type
                dst.put_u16(0); // reserved
                dst.put_u32(8); // total length
            }

            // Type 1: SerialQuery — 12 bytes: version, type=1, session_id, length=12, serial
            RtrPdu::SerialQuery { session_id, serial } => {
                dst.reserve(12);
                dst.put_u8(self.version);
                dst.put_u8(1); // PDU type
                dst.put_u16(session_id);
                dst.put_u32(12); // total length
                dst.put_u32(serial);
            }

            _ => {
                // Only ResetQuery and SerialQuery are sent by the client.
                // Other PDU types are server-to-client and are not encoded here.
                tracing::warn!("RtrCodec: attempted to encode non-client PDU");
            }
        }
        Ok(())
    }
}

// Extension for BytesMut to advance the cursor — needed for malformed PDU skipping.
trait BytesMutExt {
    fn advance(&mut self, cnt: usize);
}

impl BytesMutExt for BytesMut {
    fn advance(&mut self, cnt: usize) {
        let _ = self.split_to(cnt.min(self.len()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::BytesMut;

    fn build_cache_response(session_id: u16) -> Vec<u8> {
        // version=1, type=3, session_id, length=8
        let mut pdu = vec![1u8, 3];
        pdu.extend_from_slice(&session_id.to_be_bytes());
        pdu.extend_from_slice(&8u32.to_be_bytes());
        pdu
    }

    fn build_ipv4_prefix(
        flags: u8,
        prefix_len: u8,
        max_len: u8,
        prefix: [u8; 4],
        asn: u32,
    ) -> Vec<u8> {
        // version=1, type=4, reserved=0, length=20
        let mut pdu = vec![1u8, 4, 0, 0];
        pdu.extend_from_slice(&20u32.to_be_bytes()); // length
        pdu.push(flags);
        pdu.push(prefix_len);
        pdu.push(max_len);
        pdu.push(0); // zero padding
        pdu.extend_from_slice(&prefix);
        pdu.extend_from_slice(&asn.to_be_bytes());
        pdu
    }

    fn build_ipv6_prefix(
        flags: u8,
        prefix_len: u8,
        max_len: u8,
        prefix: [u8; 16],
        asn: u32,
    ) -> Vec<u8> {
        // version=1, type=6, reserved=0, length=32
        let mut pdu = vec![1u8, 6, 0, 0];
        pdu.extend_from_slice(&32u32.to_be_bytes()); // length
        pdu.push(flags);
        pdu.push(prefix_len);
        pdu.push(max_len);
        pdu.push(0); // zero padding
        pdu.extend_from_slice(&prefix);
        pdu.extend_from_slice(&asn.to_be_bytes());
        pdu
    }

    fn build_end_of_data_v1(
        session_id: u16,
        serial: u32,
        refresh: u32,
        retry: u32,
        expire: u32,
    ) -> Vec<u8> {
        // version=1, type=7, session_id, length=24
        let mut pdu = vec![1u8, 7];
        pdu.extend_from_slice(&session_id.to_be_bytes());
        pdu.extend_from_slice(&24u32.to_be_bytes()); // length=24
        pdu.extend_from_slice(&serial.to_be_bytes());
        pdu.extend_from_slice(&refresh.to_be_bytes());
        pdu.extend_from_slice(&retry.to_be_bytes());
        pdu.extend_from_slice(&expire.to_be_bytes());
        pdu
    }

    fn build_cache_reset() -> Vec<u8> {
        // version=1, type=8, reserved=0, length=8
        vec![1u8, 8, 0, 0, 0, 0, 0, 8]
    }

    #[test]
    fn decode_cache_response_correct_session_id() {
        let mut codec = RtrCodec::new(1);
        let raw = build_cache_response(0x1234);
        let mut buf = BytesMut::from(&raw[..]);
        let pdu = codec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(pdu, RtrPdu::CacheResponse { session_id: 0x1234 });
        assert_eq!(buf.len(), 0, "all bytes consumed");
    }

    #[test]
    fn decode_ipv4_prefix_correct_fields() {
        let mut codec = RtrCodec::new(1);
        let raw = build_ipv4_prefix(
            FLAG_ANNOUNCE,
            24, // prefix_len
            24, // max_len
            [192, 168, 1, 0],
            65001,
        );
        let mut buf = BytesMut::from(&raw[..]);
        let pdu = codec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(
            pdu,
            RtrPdu::Ipv4Prefix {
                flags: FLAG_ANNOUNCE,
                prefix_len: 24,
                max_len: 24,
                prefix: Ipv4Addr::new(192, 168, 1, 0),
                asn: 65001,
            }
        );
    }

    #[test]
    fn decode_ipv6_prefix_correct_fields() {
        let mut codec = RtrCodec::new(1);
        let mut prefix_bytes = [0u8; 16];
        prefix_bytes[0] = 0x20;
        prefix_bytes[1] = 0x01;
        prefix_bytes[2] = 0x0d;
        prefix_bytes[3] = 0xb8;
        let raw = build_ipv6_prefix(FLAG_ANNOUNCE, 32, 48, prefix_bytes, 65002);
        let mut buf = BytesMut::from(&raw[..]);
        let pdu = codec.decode(&mut buf).unwrap().unwrap();
        let expected_prefix = Ipv6Addr::from(prefix_bytes);
        assert_eq!(
            pdu,
            RtrPdu::Ipv6Prefix {
                flags: FLAG_ANNOUNCE,
                prefix_len: 32,
                max_len: 48,
                prefix: expected_prefix,
                asn: 65002,
            }
        );
    }

    #[test]
    fn decode_end_of_data_v1_correct_fields() {
        let mut codec = RtrCodec::new(1);
        let raw = build_end_of_data_v1(0x0005, 42, 3600, 600, 7200);
        let mut buf = BytesMut::from(&raw[..]);
        let pdu = codec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(
            pdu,
            RtrPdu::EndOfData {
                session_id: 0x0005,
                serial: 42,
                refresh_interval: 3600,
                retry_interval: 600,
                expire_interval: 7200,
            }
        );
    }

    #[test]
    fn decode_end_of_data_v0_defaults() {
        // RTR v0 EndOfData: length=12, no interval fields
        let mut codec = RtrCodec::new(0);
        let mut pdu = vec![0u8, 7, 0, 1]; // version=0, type=7, session_id=1
        pdu.extend_from_slice(&12u32.to_be_bytes()); // length=12
        pdu.extend_from_slice(&99u32.to_be_bytes()); // serial=99
        let mut buf = BytesMut::from(&pdu[..]);
        let result = codec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(
            result,
            RtrPdu::EndOfData {
                session_id: 1,
                serial: 99,
                refresh_interval: 3600,
                retry_interval: 600,
                expire_interval: 7200,
            }
        );
    }

    #[test]
    fn decode_cache_reset() {
        let mut codec = RtrCodec::new(1);
        let raw = build_cache_reset();
        let mut buf = BytesMut::from(&raw[..]);
        let pdu = codec.decode(&mut buf).unwrap().unwrap();
        assert_eq!(pdu, RtrPdu::CacheReset);
    }

    #[test]
    fn encode_reset_query_is_8_bytes_with_type_2() {
        let mut codec = RtrCodec::new(1);
        let mut dst = BytesMut::new();
        codec.encode(RtrPdu::ResetQuery, &mut dst).unwrap();
        assert_eq!(dst.len(), 8);
        assert_eq!(dst[0], 1, "version=1");
        assert_eq!(dst[1], 2, "type=ResetQuery");
        assert_eq!(&dst[2..4], &[0, 0], "reserved=0");
        assert_eq!(&dst[4..8], &[0, 0, 0, 8], "length=8");
    }

    #[test]
    fn encode_serial_query_correct_session_id_and_serial() {
        let mut codec = RtrCodec::new(1);
        let mut dst = BytesMut::new();
        codec
            .encode(
                RtrPdu::SerialQuery {
                    session_id: 0xABCD,
                    serial: 0x12345678,
                },
                &mut dst,
            )
            .unwrap();
        assert_eq!(dst.len(), 12);
        assert_eq!(dst[0], 1, "version=1");
        assert_eq!(dst[1], 1, "type=SerialQuery");
        assert_eq!(&dst[2..4], &[0xAB, 0xCD], "session_id");
        assert_eq!(&dst[4..8], &[0, 0, 0, 12], "length=12");
        assert_eq!(&dst[8..12], &[0x12, 0x34, 0x56, 0x78], "serial");
    }

    #[test]
    fn decode_returns_none_when_insufficient_bytes() {
        let mut codec = RtrCodec::new(1);
        // Only 5 bytes — less than the 8-byte header
        let mut buf = BytesMut::from(&[1u8, 3, 0, 1, 0][..]);
        let result = codec.decode(&mut buf).unwrap();
        assert!(result.is_none(), "should return None for partial header");
        // Buffer should be unchanged
        assert_eq!(buf.len(), 5, "bytes not consumed on partial header");
    }

    #[test]
    fn decode_returns_none_when_partial_pdu_body() {
        let mut codec = RtrCodec::new(1);
        // Header says length=20 (IPv4Prefix) but only 12 bytes present
        let mut pdu = vec![1u8, 4, 0, 0];
        pdu.extend_from_slice(&20u32.to_be_bytes()); // length=20
        pdu.extend_from_slice(&[0u8; 4]); // only 4 more bytes (need 12 more)
        let mut buf = BytesMut::from(&pdu[..]);
        let result = codec.decode(&mut buf).unwrap();
        assert!(result.is_none(), "should return None for partial PDU body");
        // Buffer should be unchanged (bytes reserved but not consumed)
        assert_eq!(buf.len(), 12, "bytes not consumed on partial body");
    }
}
