//! Frame codec: `type u8 | flags u8 | transfer u32 | file u32 | offset u64 | len u32 | body`.
//!
//! All integers are big-endian. Decoding borrows the body and allocates nothing.

use crate::channel::TransportChannel;
use crate::error::WireError;
use crate::message::FrameType;

/// Encoded header size.
pub const HEADER_LEN: usize = 22;

/// Fixed-size frame header, without the body length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub kind: FrameType,
    pub transfer: u32,
    pub file: u32,
    pub offset: u64,
}

/// One frame. No flag bits are defined yet, so the flags byte is always zero.
/// `Debug` omits the body, which may hold names or clipboard text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Frame<'a> {
    pub header: FrameHeader,
    pub body: &'a [u8],
}

impl core::fmt::Debug for Frame<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Frame")
            .field("header", &self.header)
            .field("body_len", &self.body.len())
            .finish()
    }
}

fn check_limits(len: usize, offset: u64, channel: TransportChannel) -> Result<(), WireError> {
    let max = channel.max_body();
    if len > max {
        return Err(WireError::BodyTooLarge { len, max });
    }
    offset
        .checked_add(len as u64)
        .map(|_| ())
        .ok_or(WireError::OffsetOverflow)
}

/// Returns true if a frame with `body_len` fits into a record that already
/// holds `current_len` plaintext bytes on `channel`.
pub const fn record_fits(current_len: usize, body_len: usize, channel: TransportChannel) -> bool {
    match HEADER_LEN.checked_add(body_len) {
        Some(frame_len) => match current_len.checked_add(frame_len) {
            Some(total) => total <= channel.max_plaintext(),
            None => false,
        },
        None => false,
    }
}

impl<'a> Frame<'a> {
    /// Appends the encoded frame to `out`, enforcing both single-frame limits
    /// and the cumulative record plaintext ceiling on `channel`.
    /// On error `out` is unchanged.
    pub fn encode(&self, channel: TransportChannel, out: &mut Vec<u8>) -> Result<(), WireError> {
        check_limits(self.body.len(), self.header.offset, channel)?;
        let frame_len = HEADER_LEN + self.body.len();
        let max_record = channel.max_plaintext();
        let new_len = out
            .len()
            .checked_add(frame_len)
            .ok_or(WireError::RecordTooLarge {
                len: usize::MAX,
                max: max_record,
            })?;
        if new_len > max_record {
            return Err(WireError::RecordTooLarge {
                len: new_len,
                max: max_record,
            });
        }
        let h = &self.header;
        out.reserve(frame_len);
        out.extend_from_slice(&[h.kind as u8, 0]);
        out.extend_from_slice(&h.transfer.to_be_bytes());
        out.extend_from_slice(&h.file.to_be_bytes());
        out.extend_from_slice(&h.offset.to_be_bytes());
        // Fits: `check_limits` bounds the length far below `u32::MAX`.
        out.extend_from_slice(&(self.body.len() as u32).to_be_bytes());
        out.extend_from_slice(self.body);
        Ok(())
    }

    /// Decodes one frame from a record and returns the bytes after it.
    pub fn decode(
        input: &'a [u8],
        channel: TransportChannel,
    ) -> Result<(Self, &'a [u8]), WireError> {
        let truncated = |need| WireError::Truncated {
            need,
            have: input.len(),
        };
        let mut rest = input;
        let [kind, flags] = take(&mut rest).ok_or(truncated(HEADER_LEN))?;
        let transfer = take(&mut rest).ok_or(truncated(HEADER_LEN))?;
        let file = take(&mut rest).ok_or(truncated(HEADER_LEN))?;
        let offset = take(&mut rest).ok_or(truncated(HEADER_LEN))?;
        let len = take(&mut rest).ok_or(truncated(HEADER_LEN))?;

        let kind = FrameType::try_from(kind)?;
        if flags != 0 {
            return Err(WireError::BadFlags(flags));
        }
        let offset = u64::from_be_bytes(offset);
        let len = u32::from_be_bytes(len) as usize;
        check_limits(len, offset, channel)?;
        let (body, rest) = rest
            .split_at_checked(len)
            .ok_or(truncated(HEADER_LEN + len))?;
        let header = FrameHeader {
            kind,
            transfer: u32::from_be_bytes(transfer),
            file: u32::from_be_bytes(file),
            offset,
        };
        Ok((Self { header, body }, rest))
    }
}

fn take<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
    let (head, tail) = input.split_first_chunk::<N>()?;
    *input = tail;
    Some(*head)
}
