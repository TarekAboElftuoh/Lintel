//! Error types. They never carry paths, names or secret bytes, so they are safe to log.

use thiserror::Error;

/// Rejected preface or frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum WireError {
    #[error("input ends early: need {need} bytes, have {have}")]
    Truncated { need: usize, have: usize },
    #[error("peer speaks the removed legacy protocol; update the other device")]
    LegacyPeer,
    #[error("unknown preface magic")]
    BadMagic,
    #[error("unsupported protocol version {0}")]
    BadVersion(u8),
    #[error("unknown handshake pattern {0}")]
    BadPattern(u8),
    #[error("unknown cipher suite {0}")]
    BadSuite(u8),
    #[error("invalid offered suites mask {0:#06x}")]
    BadOfferedSuites(u16),
    #[error("unknown frame type {0}")]
    BadType(u8),
    #[error("undefined flag bits {0:#04x}")]
    BadFlags(u8),
    #[error("unknown channel id {0}")]
    BadChannel(u8),
    #[error("unexpected {extra} trailing bytes")]
    TrailingBytes { extra: usize },
    #[error("body of {len} bytes exceeds the channel limit of {max}")]
    BodyTooLarge { len: usize, max: usize },
    #[error("record plaintext of {len} bytes exceeds the channel limit of {max}")]
    RecordTooLarge { len: usize, max: usize },
    #[error("offset plus length overflows")]
    OffsetOverflow,
}

/// Rejected relative path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PathError {
    #[error("path is empty")]
    Empty,
    #[error("path is absolute")]
    Absolute,
    #[error("path has a drive prefix")]
    DrivePrefix,
    #[error("path has a control character")]
    ControlChar,
    #[error("path has an illegal character")]
    IllegalChar,
    #[error("path has a colon")]
    Colon,
    #[error("path has an empty component")]
    EmptyComponent,
    #[error("path has a `.` or `..` component")]
    DotComponent,
    #[error("a component ends with a dot or space")]
    TrailingDotOrSpace,
    #[error("a component is a reserved device name")]
    ReservedName,
    #[error("a component is too long")]
    ComponentTooLong,
    #[error("path is too deep")]
    TooDeep,
}

/// Rejected manifest entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ManifestError {
    #[error("the same path is listed twice")]
    Duplicate,
    #[error("two paths differ only by letter case")]
    CaseCollision,
    #[error("a path is both a file and a folder")]
    FileAsFolder,
    #[error("total size overflows")]
    SizeOverflow,
    #[error("too many entries")]
    TooManyEntries,
}

/// Rejected extent, leaf or resume offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ResumeError {
    #[error("range is outside the file")]
    OutOfBounds,
    #[error("leaf has not been fully received")]
    LeafIncomplete,
    #[error("leaf digest does not match")]
    DigestMismatch,
    #[error("offset is past the verified data")]
    Unverified,
    #[error("too many separate ranges")]
    TooFragmented,
}
