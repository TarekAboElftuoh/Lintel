use std::borrow::Cow;

use lintel_proto::{Frame, TransportChannel};

use super::{Body, Done, Message, paths};
use crate::error::CoreError;

fn str8(out: &mut Vec<u8>, s: &str) -> Result<(), CoreError> {
    let len = u8::try_from(s.len()).map_err(|_| CoreError::Violation("str8 too long"))?;
    out.push(len);
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

fn str16(out: &mut Vec<u8>, s: &str) -> Result<(), CoreError> {
    let len = u16::try_from(s.len()).map_err(|_| CoreError::Violation("str16 too long"))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

impl Message {
    /// File data is borrowed: it is most of what is ever sent.
    fn body_bytes(&self) -> Result<Cow<'_, [u8]>, CoreError> {
        let mut o = Vec::new();
        match &self.body {
            Body::Hello(h) => {
                o.extend_from_slice(&h.session_id);
                o.push(h.channel_type);
                o.extend_from_slice(&h.group_id);
                o.extend_from_slice(&h.caps.to_be_bytes());
                str8(&mut o, &h.name)?;
            }
            Body::Offer {
                entries,
                bytes,
                title,
            } => {
                o.extend_from_slice(&entries.to_be_bytes());
                o.extend_from_slice(&bytes.to_be_bytes());
                str16(&mut o, title)?;
            }
            Body::Accept { conflict } => o.push(*conflict),
            Body::Decline { code } | Body::Abort { code } | Body::Error { code } => {
                o.extend_from_slice(&code.to_be_bytes());
            }
            Body::Manifest(entries) => {
                for e in entries {
                    o.push(if e.file.is_some() { 1 } else { 2 });
                    str16(&mut o, &e.path)?;
                    if let Some((size, mtime)) = e.file {
                        o.extend_from_slice(&size.to_be_bytes());
                        o.extend_from_slice(&mtime.to_be_bytes());
                    }
                }
            }
            Body::Range(data) => return Ok(Cow::Borrowed(data)),
            Body::Ack { len, status } => {
                o.extend_from_slice(&len.to_be_bytes());
                o.push(*status);
            }
            Body::Credit { granted } => o.extend_from_slice(&granted.to_be_bytes()),
            Body::Ping(token) | Body::Pong(token) => o.extend_from_slice(token),
            Body::Done(done) => match done {
                Done::Leaf(digest) => {
                    o.push(1);
                    o.extend_from_slice(digest);
                }
                Done::File(root) => {
                    o.push(2);
                    o.extend_from_slice(root);
                }
                Done::Transfer => o.push(3),
                Done::Manifest(count) => {
                    o.push(4);
                    o.extend_from_slice(&count.to_be_bytes());
                }
            },
            Body::Clip { total, kind, bytes } => {
                o.extend_from_slice(&total.to_be_bytes());
                o.push(*kind);
                o.extend_from_slice(bytes);
            }
            Body::Paths { seq, paths } => paths::encode_paths(*seq, paths, &mut o)?,
            Body::Cadence { max_silence_ms } => paths::encode_cadence(*max_silence_ms, &mut o)?,
        }
        Ok(Cow::Owned(o))
    }

    /// Appends this frame to a record plaintext for `channel`.
    pub fn encode(&self, channel: TransportChannel, out: &mut Vec<u8>) -> Result<(), CoreError> {
        let body = self.body_bytes()?;
        Frame {
            header: self.header(),
            body: &body,
        }
        .encode(channel, out)?;
        Ok(())
    }
}
