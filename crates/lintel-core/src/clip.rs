//! Clipboard frames (protocol §6 `CLIP`): 1 byte to 1 MiB of text or PNG.

use zeroize::Zeroizing;

use crate::error::CoreError;
use crate::session::Ranges;
use crate::wire::{Body, Message};

pub const MAX_CLIP: usize = 1 << 20;
pub const TEXT: u8 = 1;
pub const PNG: u8 = 2;
const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

fn valid_content(kind: u8, bytes: &[u8]) -> bool {
    match kind {
        TEXT => std::str::from_utf8(bytes).is_ok(),
        PNG => bytes.starts_with(PNG_MAGIC),
        _ => false,
    }
}

/// Splits a clipboard into frames of at most `chunk` bytes.
pub fn split(id: u32, kind: u8, bytes: &[u8], chunk: usize) -> Result<Vec<Message>, CoreError> {
    if id == 0 || bytes.is_empty() || bytes.len() > MAX_CLIP || !valid_content(kind, bytes) {
        return Err(CoreError::Violation("clipboard content"));
    }
    let total = bytes.len() as u32;
    let chunks = bytes.chunks(chunk.max(1)).enumerate();
    Ok(chunks
        .map(|(i, part)| {
            let body = Body::Clip {
                total,
                kind,
                bytes: Zeroizing::new(part.to_vec()),
            };
            Message::new(id, 0, (i * chunk.max(1)) as u64, body)
        })
        .collect())
}

struct Partial {
    id: u32,
    kind: u8,
    bytes: Zeroizing<Vec<u8>>,
    have: Ranges,
}

/// Reassembles one clipboard at a time. Ids only move forward.
#[derive(Default)]
pub struct ClipReceiver {
    enabled: bool,
    finished: u32,
    partial: Option<Partial>,
}

/// What a chunk led to.
pub enum Clip {
    Pending,
    Ready {
        kind: u8,
        bytes: Zeroizing<Vec<u8>>,
    },
    /// The feature is off: drop it and answer `ERROR(11)`.
    Disabled,
}

impl ClipReceiver {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    /// Forgets the previous run of the peer app, whose ids started over.
    pub fn reset(&mut self) {
        *self = Self::new(self.enabled);
    }

    pub fn chunk(
        &mut self,
        id: u32,
        offset: u64,
        total: u32,
        kind: u8,
        data: &[u8],
    ) -> Result<Clip, CoreError> {
        const BAD: CoreError = CoreError::Violation("clipboard frame");
        let size = total as usize;
        let start = usize::try_from(offset).map_err(|_| BAD)?;
        let end = start.checked_add(data.len()).ok_or(BAD)?;
        if id == 0 || size == 0 || size > MAX_CLIP || end > size || ![TEXT, PNG].contains(&kind) {
            return Err(BAD);
        }
        if !self.enabled {
            return Ok(Clip::Disabled);
        }
        if id <= self.finished {
            return Ok(Clip::Pending);
        }
        if self.partial.as_ref().is_none_or(|p| p.id < id) {
            let bytes = Zeroizing::new(vec![0; size]);
            self.partial = Some(Partial {
                id,
                kind,
                bytes,
                have: Ranges::default(),
            });
        }
        let Some(p) = self.partial.as_mut().filter(|p| p.id == id) else {
            return Ok(Clip::Pending);
        };
        if p.kind != kind || p.bytes.len() != size {
            return Err(BAD);
        }
        p.bytes[start..end].copy_from_slice(data);
        p.have.insert(offset, data.len() as u64);
        if !p.have.covers(0, u64::from(total)) {
            return Ok(Clip::Pending);
        }
        let bytes = std::mem::take(&mut p.bytes);
        self.partial = None;
        self.finished = id;
        if !valid_content(kind, &bytes) {
            return Err(BAD);
        }
        Ok(Clip::Ready { kind, bytes })
    }
}
