//! Typed frame bodies of protocol §6 on top of `lintel_proto::Frame`.

mod decode;
mod encode;
mod paths;

pub use paths::{MAX_CADENCE_MS, MAX_PATHS, MIN_CADENCE_MS, PeerPath};

use lintel_proto::{FrameHeader, FrameType};
use zeroize::Zeroizing;

/// `ACK` status values.
pub mod ack {
    pub const STORED: u8 = 1;
    pub const VERIFIED: u8 = 2;
    pub const RESEND: u8 = 3;
    pub const MANIFEST: u8 = 4;
    pub const COMMITTED: u8 = 5;
    pub const COMPLETE: u8 = 6;
    pub const MANIFEST_COMPLETE: u8 = 7;
    pub const SKIPPED: u8 = 8;
}

#[derive(Clone, PartialEq, Eq)]
pub struct Hello {
    pub session_id: [u8; 16],
    pub channel_type: u8,
    pub group_id: [u8; 16],
    pub caps: u32,
    pub name: String,
}

/// A manifest entry as sent. The path is untrusted until `RelPath::parse`.
#[derive(Clone, PartialEq, Eq)]
pub struct WireEntry {
    pub path: String,
    /// `Some((size, mtime_ms))` for files, `None` for folders.
    pub file: Option<(u64, i64)>,
}

impl WireEntry {
    /// Encoded size.
    pub fn len(&self) -> usize {
        3 + self.path.len() + if self.file.is_some() { 16 } else { 0 }
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Leaf([u8; 32]),
    File([u8; 32]),
    Transfer,
    Manifest(u32),
}

#[derive(Clone, PartialEq, Eq)]
pub enum Body {
    Hello(Hello),
    Offer {
        entries: u32,
        bytes: u64,
        title: String,
    },
    Accept {
        conflict: u8,
    },
    Decline {
        code: u16,
    },
    Manifest(Vec<WireEntry>),
    Range(Vec<u8>),
    Ack {
        len: u64,
        status: u8,
    },
    Credit {
        granted: u64,
    },
    Ping([u8; 8]),
    Pong([u8; 8]),
    Abort {
        code: u16,
    },
    Done(Done),
    Clip {
        total: u32,
        kind: u8,
        bytes: Zeroizing<Vec<u8>>,
    },
    Error {
        code: u16,
    },
    Paths {
        seq: u32,
        paths: Vec<PeerPath>,
    },
    Cadence {
        max_silence_ms: u32,
    },
}

/// One frame. `Debug` shows the header only: bodies hold names and content.
#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    pub transfer: u32,
    pub file: u32,
    pub offset: u64,
    pub body: Body,
}

impl Message {
    pub fn new(transfer: u32, file: u32, offset: u64, body: Body) -> Self {
        Self {
            transfer,
            file,
            offset,
            body,
        }
    }

    /// A frame that uses no header field.
    pub fn bare(body: Body) -> Self {
        Self::new(0, 0, 0, body)
    }

    pub fn kind(&self) -> FrameType {
        match self.body {
            Body::Hello(_) => FrameType::Hello,
            Body::Offer { .. } => FrameType::Offer,
            Body::Accept { .. } => FrameType::Accept,
            Body::Decline { .. } => FrameType::Decline,
            Body::Manifest(_) => FrameType::Manifest,
            Body::Range(_) => FrameType::Range,
            Body::Ack { .. } => FrameType::Ack,
            Body::Credit { .. } => FrameType::Credit,
            Body::Ping(_) => FrameType::Ping,
            Body::Pong(_) => FrameType::Pong,
            Body::Abort { .. } => FrameType::Abort,
            Body::Done(_) => FrameType::Done,
            Body::Clip { .. } => FrameType::Clip,
            Body::Error { .. } => FrameType::Error,
            Body::Paths { .. } => FrameType::Paths,
            Body::Cadence { .. } => FrameType::Cadence,
        }
    }

    pub fn header(&self) -> FrameHeader {
        FrameHeader {
            kind: self.kind(),
            transfer: self.transfer,
            file: self.file,
            offset: self.offset,
        }
    }
}

impl core::fmt::Debug for Message {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?}", self.header())
    }
}
