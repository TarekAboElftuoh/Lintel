//! Strict body parsing: unused header fields are zero, no trailing bytes.

use lintel_proto::{Frame, FrameType, TransportChannel};

use super::{Body, Done, Hello, Message, WireEntry, ack, paths};
use crate::error::CoreError;

const BAD: CoreError = CoreError::Violation("malformed frame");

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CoreError> {
        let (head, tail) = self.0.split_at_checked(n).ok_or(BAD)?;
        self.0 = tail;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], CoreError> {
        self.take(N)?.try_into().map_err(|_| BAD)
    }
    fn u8(&mut self) -> Result<u8, CoreError> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, CoreError> {
        self.array().map(u16::from_be_bytes)
    }
    fn u32(&mut self) -> Result<u32, CoreError> {
        self.array().map(u32::from_be_bytes)
    }
    fn u64(&mut self) -> Result<u64, CoreError> {
        self.array().map(u64::from_be_bytes)
    }
    fn text(&mut self, len: usize) -> Result<String, CoreError> {
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| BAD)
    }
    fn rest(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0).to_vec()
    }
}

/// Control characters and BiDi overrides, refused in names and titles.
fn clean(s: String, max: usize) -> Result<String, CoreError> {
    let spoof = |c: char| {
        c.is_control()
            || matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}'
                | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    };
    if s.len() > max || s.chars().any(spoof) {
        Err(BAD)
    } else {
        Ok(s)
    }
}

/// Parses `HELLO`, ignoring trailing bytes and unknown caps.
fn hello(c: &mut Cursor<'_>) -> Result<Body, CoreError> {
    let session_id = c.array()?;
    let channel_type = c.u8()?;
    let group_id: [u8; 16] = c.array()?;
    let caps = c.u32()?;
    let len = c.u8()? as usize;
    let name = clean(c.text(len)?, 64)?;
    c.rest();
    if group_id == [0; 16] {
        return Err(BAD);
    }
    Ok(Body::Hello(Hello {
        session_id,
        channel_type,
        group_id,
        caps,
        name,
    }))
}

impl Message {
    fn decode_body(frame: &Frame<'_>) -> Result<Body, CoreError> {
        let mut c = Cursor(frame.body);
        let body = match frame.header.kind {
            FrameType::Hello => hello(&mut c)?,
            FrameType::Offer => {
                let entries = c.u32()?;
                let bytes = c.u64()?;
                let len = c.u16()? as usize;
                Body::Offer {
                    entries,
                    bytes,
                    title: clean(c.text(len)?, 255)?,
                }
            }
            FrameType::Accept => {
                let conflict = c.u8()?;
                if !(1..=3).contains(&conflict) {
                    return Err(BAD);
                }
                Body::Accept { conflict }
            }
            FrameType::Decline => Body::Decline { code: c.u16()? },
            FrameType::Abort => Body::Abort { code: c.u16()? },
            FrameType::Error => Body::Error { code: c.u16()? },
            FrameType::Manifest => {
                let mut entries = Vec::new();
                while !c.0.is_empty() {
                    let kind = c.u8()?;
                    let len = c.u16()? as usize;
                    let path = c.text(len)?;
                    let file = match kind {
                        1 => Some((c.u64()?, c.u64()? as i64)),
                        2 => None,
                        _ => return Err(BAD),
                    };
                    entries.push(WireEntry { path, file });
                }
                if entries.is_empty() {
                    return Err(BAD);
                }
                Body::Manifest(entries)
            }
            FrameType::Range => Body::Range(c.rest()),
            FrameType::Ack => {
                let len = c.u64()?;
                let status = c.u8()?;
                if !(ack::STORED..=ack::SKIPPED).contains(&status) {
                    return Err(BAD);
                }
                Body::Ack { len, status }
            }
            FrameType::Credit => Body::Credit { granted: c.u64()? },
            FrameType::Ping => Body::Ping(c.array()?),
            FrameType::Pong => Body::Pong(c.array()?),
            FrameType::Done => Body::Done(match c.u8()? {
                1 => Done::Leaf(c.array()?),
                2 => Done::File(c.array()?),
                3 => Done::Transfer,
                4 => Done::Manifest(c.u32()?),
                _ => return Err(BAD),
            }),
            FrameType::Clip => {
                let total = c.u32()?;
                let kind = c.u8()?;
                Body::Clip {
                    total,
                    kind,
                    bytes: zeroize::Zeroizing::new(c.rest()),
                }
            }
            FrameType::Paths => {
                let (seq, paths) = paths::decode_paths(std::mem::take(&mut c.0))?;
                Body::Paths { seq, paths }
            }
            FrameType::Cadence => {
                let max_silence_ms = paths::decode_cadence(std::mem::take(&mut c.0))?;
                Body::Cadence { max_silence_ms }
            }
        };
        if c.0.is_empty() { Ok(body) } else { Err(BAD) }
    }

    /// Every frame but these names a transfer (or clip), and 0 is none.
    fn names_a_transfer(&self) -> bool {
        matches!(
            self.body,
            Body::Hello(_)
                | Body::Credit { .. }
                | Body::Ping(_)
                | Body::Pong(_)
                | Body::Abort { .. }
                | Body::Error { .. }
                | Body::Paths { .. }
                | Body::Cadence { .. }
        ) || self.transfer != 0
    }

    /// Refuses nonzero header fields that the type does not use.
    fn unused_fields_are_zero(&self) -> bool {
        let (t, f, o) = (self.transfer == 0, self.file == 0, self.offset == 0);
        match &self.body {
            Body::Hello(_)
            | Body::Credit { .. }
            | Body::Ping(_)
            | Body::Pong(_)
            | Body::Paths { .. }
            | Body::Cadence { .. } => t && f && o,
            Body::Offer { .. } | Body::Accept { .. } | Body::Decline { .. } => f && o,
            Body::Abort { .. } => f && o,
            Body::Manifest(_) | Body::Error { .. } => o,
            Body::Range(_) => true,
            Body::Ack { status, len } => match *status {
                ack::COMPLETE => f && o && *len == 0,
                ack::MANIFEST_COMPLETE => f && o,
                ack::SKIPPED => o && *len == 0,
                ack::MANIFEST | ack::COMMITTED => o,
                _ => true,
            },
            Body::Done(Done::Leaf(_)) => true,
            Body::Done(Done::File(_)) => o,
            Body::Done(_) => f && o,
            Body::Clip { .. } => f,
        }
    }

    /// Decodes every frame of one record.
    pub fn decode_record(
        mut input: &[u8],
        channel: TransportChannel,
    ) -> Result<Vec<Self>, CoreError> {
        let mut out = Vec::new();
        if input.is_empty() {
            return Err(BAD);
        }
        while !input.is_empty() {
            let (frame, rest) = Frame::decode(input, channel)?;
            let h = frame.header;
            let body = Self::decode_body(&frame)?;
            let message = Self::new(h.transfer, h.file, h.offset, body);
            if !message.unused_fields_are_zero() || !message.names_a_transfer() {
                return Err(BAD);
            }
            out.push(message);
            input = rest;
        }
        Ok(out)
    }
}
