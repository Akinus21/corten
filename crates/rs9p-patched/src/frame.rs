//! 9P wire-format frame codec.
//!
//! 9P2000.L wire format (matching the Linux kernel's `p9pdu_finalize`):
//!   [size(4 bytes LE)] [type(1)] [tag(2)] [args(size bytes)]
//!
//! `size` counts only the args, NOT the size field itself nor the
//! type/tag headers. The total PDU bytes = size + 7.
//!
//! The frame codec's job is to extract the body (= type + tag + args)
//! from the TCP stream so the rs9p protocol layer can parse it.
//! The body length = 1 + 2 + size = size + 3.
//!
//! The previous implementation treated the 4-byte prefix as the body
//! length directly, which caused the server to read only `size` bytes
//! instead of `size + 3` — silently dropping every kernel message with
//! an UnexpectedEof while trying to read the last 3 bytes of the args.

use bytes::{Buf, BytesMut};
use std::io;
use tokio_util::codec::{Decoder, Encoder};

/// 9P frame decoder.
///
/// Reads 4-byte little-endian size field, then returns the body
/// (size + 3 bytes: 1 byte type + 2 byte tag + size bytes args).
pub struct NinePFrameDecoder;

impl Decoder for NinePFrameDecoder {
    type Item = BytesMut;
    type Error = io::Error;

    fn decode(&mut self, src: &mut BytesMut) -> io::Result<Option<BytesMut>> {
        if src.len() < 4 {
            return Ok(None);
        }
        let size = u32::from_le_bytes([src[0], src[1], src[2], src[3]]) as usize;
        let n = size + 3;
        if src.len() < 4 + n {
            return Ok(None);
        }
        src.advance(4);
        Ok(Some(src.split_to(n)))
    }
}

/// 9P frame encoder.
///
/// Writes 4-byte little-endian size field (= args length), then the
/// body (type + tag + args).
pub struct NinePFrameEncoder;

impl Encoder<BytesMut> for NinePFrameEncoder {
    type Error = io::Error;

    fn encode(&mut self, data: BytesMut, dst: &mut BytesMut) -> io::Result<()> {
        // data = type(1) + tag(2) + args(args_len)
        let args_len = (data.len() as u32).saturating_sub(3);
        dst.extend_from_slice(&args_len.to_le_bytes());
        dst.extend_from_slice(&data);
        Ok(())
    }
}
