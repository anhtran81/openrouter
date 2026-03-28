use crate::bgp::messages::{
    BgpMessage, BgpMessageError, BGP_HEADER_LEN, BGP_MARKER, BGP_MAX_MSG_LEN,
};
use bytes::{BufMut, BytesMut};
use thiserror::Error;
use tokio_util::codec::{Decoder, Encoder};

#[derive(Debug, Error)]
pub(crate) enum BgpCodecError {
    #[error("invalid BGP marker")]
    InvalidMarker,
    #[error("invalid BGP message length: {0}")]
    InvalidLength(usize),
    #[error("message parse error: {0}")]
    ParseError(#[from] BgpMessageError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub(crate) struct BgpCodec;

impl Decoder for BgpCodec {
    type Item = BgpMessage;
    type Error = BgpCodecError;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<BgpMessage>, BgpCodecError> {
        // Need at least the fixed 19-byte header
        if src.len() < BGP_HEADER_LEN {
            src.reserve(BGP_HEADER_LEN - src.len());
            return Ok(None);
        }
        // Validate 16-byte all-0xFF marker
        if src[..16] != BGP_MARKER {
            return Err(BgpCodecError::InvalidMarker);
        }
        // Total message length from header (bytes 16-17, big-endian)
        let msg_len = u16::from_be_bytes([src[16], src[17]]) as usize;
        if !(BGP_HEADER_LEN..=BGP_MAX_MSG_LEN).contains(&msg_len) {
            return Err(BgpCodecError::InvalidLength(msg_len));
        }
        // Not enough bytes for the full message yet — wait for more
        if src.len() < msg_len {
            src.reserve(msg_len - src.len());
            return Ok(None);
        }
        // Consume exactly msg_len bytes from the buffer
        let frame = src.split_to(msg_len);
        let msg_type = frame[18];
        let payload = &frame[BGP_HEADER_LEN..];
        let msg = BgpMessage::decode(msg_type, payload)?;
        Ok(Some(msg))
    }
}

impl Encoder<BgpMessage> for BgpCodec {
    type Error = BgpCodecError;

    fn encode(&mut self, item: BgpMessage, dst: &mut BytesMut) -> Result<(), BgpCodecError> {
        let encoded = item.encode();
        dst.reserve(encoded.len());
        dst.put_slice(&encoded);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_keepalive_frame() -> Vec<u8> {
        let mut frame = vec![0xFF; 16]; // marker
        frame.extend_from_slice(&19u16.to_be_bytes()); // length = 19
        frame.push(4u8); // type = KEEPALIVE (RFC 4271 §4.1)
        frame
    }

    #[test]
    fn test_decode_too_short() {
        let mut codec = BgpCodec;
        let mut buf = BytesMut::from(&[0xFF; 10][..]);
        let result = codec.decode(&mut buf).expect("should return Ok");
        assert!(result.is_none(), "should return Ok(None) for short buffer");
        assert_eq!(buf.len(), 10, "buffer should not be advanced");
    }

    #[test]
    fn test_decode_invalid_marker() {
        let mut codec = BgpCodec;
        // 19 bytes: first byte is 0xFE (not 0xFF)
        let mut frame = vec![0xFE];
        frame.extend_from_slice(&[0xFF; 15]);
        frame.extend_from_slice(&19u16.to_be_bytes());
        frame.push(4u8);
        let mut buf = BytesMut::from(&frame[..]);
        let result = codec.decode(&mut buf);
        assert!(matches!(result, Err(BgpCodecError::InvalidMarker)));
    }

    #[test]
    fn test_decode_invalid_length_too_small() {
        let mut codec = BgpCodec;
        let mut frame = vec![0xFF; 16]; // valid marker
        frame.extend_from_slice(&18u16.to_be_bytes()); // length = 18 (too small)
        frame.push(4u8);
        let mut buf = BytesMut::from(&frame[..]);
        let result = codec.decode(&mut buf);
        assert!(matches!(result, Err(BgpCodecError::InvalidLength(18))));
    }

    #[test]
    fn test_decode_invalid_length_too_large() {
        let mut codec = BgpCodec;
        let mut frame = vec![0xFF; 16]; // valid marker
        frame.extend_from_slice(&4097u16.to_be_bytes()); // length = 4097 (too large)
        frame.push(4u8);
        let mut buf = BytesMut::from(&frame[..]);
        let result = codec.decode(&mut buf);
        assert!(matches!(result, Err(BgpCodecError::InvalidLength(4097))));
    }

    #[test]
    fn test_decode_partial_message() {
        // Declares length=21 (2 extra bytes) but only 20 bytes present
        let mut codec = BgpCodec;
        let mut frame = vec![0xFF; 16]; // marker
        frame.extend_from_slice(&21u16.to_be_bytes()); // declared length = 21
        frame.push(4u8); // type = KEEPALIVE
        frame.push(0u8); // extra byte (only 20 of 21 present)
        assert_eq!(frame.len(), 20);
        let mut buf = BytesMut::from(&frame[..]);
        let result = codec.decode(&mut buf).expect("should return Ok");
        assert!(result.is_none(), "partial frame should return Ok(None)");
        assert_eq!(buf.len(), 20, "all 20 bytes should remain in buffer");
    }

    #[test]
    fn test_decode_keepalive() {
        let mut codec = BgpCodec;
        let frame = make_keepalive_frame();
        let mut buf = BytesMut::from(&frame[..]);
        let result = codec.decode(&mut buf).expect("should succeed");
        assert_eq!(result, Some(BgpMessage::Keepalive));
        assert_eq!(buf.len(), 0, "buffer should be empty after consuming frame");
    }

    #[test]
    fn test_encode_keepalive() {
        let mut codec = BgpCodec;
        let mut dst = BytesMut::new();
        codec
            .encode(BgpMessage::Keepalive, &mut dst)
            .expect("should encode");
        assert_eq!(dst.len(), 19, "encoded KEEPALIVE must be 19 bytes");
    }
}
