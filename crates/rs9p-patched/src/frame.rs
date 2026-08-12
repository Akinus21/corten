//! 9P wire-format frame codec.
//!
//! 9P2000.L wire format (matching the Linux kernel's `p9pdu_finalize`):
//!   [size(4 bytes LE)] [type(1)] [tag(2)] [args(size - 7 bytes)]
//!
//! `size` is the size of the COMPLETE message, INCLUDING the 4-byte
//! size field itself. Total PDU bytes on the wire = size.
//!
//! The frame codec's job is to extract the body (= type + tag + args)
//! from the TCP stream so the rs9p protocol layer can parse it.
//! The body length = size - 4 (everything after the size field).
//!
//! A previous implementation treated `size` as counting only the args
//! (body length = size + 3), which does not match what the Linux
//! kernel's v9fs client actually sends. That off-by-7 miscalculation
//! caused every frame after the first (RVersion) to be misaligned:
//! the decoder would consume bytes belonging to the start of the next
//! message, producing "bytes remaining on stream" errors and silently
//! desyncing the connection for the rest of its lifetime.

use bytes::{Buf, BytesMut};
use std::io;
use tokio_util::codec::{Decoder, Encoder};

/// 9P frame decoder.
///
/// Reads the 4-byte little-endian total-size field, then returns the
/// body (size - 4 bytes: 1 byte type + 2 byte tag + args).
pub struct NinePFrameDecoder;

impl Decoder for NinePFrameDecoder {
    type Item = BytesMut;
    type Error = io::Error;

    fn decode(&mut self, src: &mut BytesMut) -> io::Result<Option<BytesMut>> {
        if src.len() < 4 {
            return Ok(None);
        }
        let size = u32::from_le_bytes([src[0], src[1], src[2], src[3]]) as usize;
        if size < 7 {
            // Smallest valid 9P message is size(4) + type(1) + tag(2)
            // with zero args.
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("9P frame size field too small: {}", size),
            ));
        }
        if src.len() < size {
            return Ok(None);
        }
        src.advance(4);
        Ok(Some(src.split_to(size - 4)))
    }
}

/// 9P frame encoder.
///
/// Writes 4-byte little-endian total-size field (= 4 + body length),
/// then the body (type + tag + args).
pub struct NinePFrameEncoder;

impl Encoder<BytesMut> for NinePFrameEncoder {
    type Error = io::Error;

    fn encode(&mut self, data: BytesMut, dst: &mut BytesMut) -> io::Result<()> {
        // data = type(1) + tag(2) + args(args_len)
        let total_size = (data.len() as u32) + 4;
        dst.extend_from_slice(&total_size.to_le_bytes());
        dst.extend_from_slice(&data);
        Ok(())
    }
}
