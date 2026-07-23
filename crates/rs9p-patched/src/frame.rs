//! 9P wire-format frame codec.
//!
//! 9P wire format: 4-byte little-endian length, followed by `length`
//! bytes of body. The body is what the 9P protocol uses (size placeholder,
//! type, tag, args). The body is delivered to the rs9p protocol layer
//! without the leading 4-byte length field.
//!
//! The previous version of this crate used tokio_util's
//! `LengthDelimitedCodec`, but that codec delivers the body starting
//! at offset 0 of the buffer, which causes it to include the length
//! field. The protocol layer then mis-reads the length field as the
//! pdu-size placeholder, and the type byte as the first body field.
//! All subsequent reads are shifted, which is the silent protocol
//! corruption that has been causing the mount to EIO since day one.
//!
//! This custom codec reads the length field, advances past it, and
//! returns the body. The body is exactly `length` bytes.

use bytes::{Buf, BytesMut};
use std::io;
use tokio_util::codec::{Decoder, Encoder};

/// 9P frame decoder.
///
/// Reads 4-byte little-endian length, advances past it, returns the
/// body (exactly `length` bytes).
pub struct NinePFrameDecoder;

impl Decoder for NinePFrameDecoder {
    type Item = BytesMut;
    type Error = io::Error;

    fn decode(&mut self, src: &mut BytesMut) -> io::Result<Option<BytesMut>> {
        if src.len() < 4 {
            return Ok(None);
        }
        let n = u32::from_le_bytes([src[0], src[1], src[2], src[3]]) as usize;
        if src.len() < 4 + n {
            return Ok(None);
        }
        src.advance(4);
        Ok(Some(src.split_to(n)))
    }
}

/// 9P frame encoder.
///
/// Writes 4-byte little-endian length, then the body.
pub struct NinePFrameEncoder;

impl Encoder<BytesMut> for NinePFrameEncoder {
    type Error = io::Error;

    fn encode(&mut self, data: BytesMut, dst: &mut BytesMut) -> io::Result<()> {
        let n = data.len() as u32;
        dst.extend_from_slice(&n.to_le_bytes());
        dst.extend_from_slice(&data);
        Ok(())
    }
}
