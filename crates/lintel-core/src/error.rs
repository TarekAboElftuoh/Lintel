//! Errors and the wire `code u16` values of protocol §9. No paths or names.

use lintel_crypto::CryptoError;
use lintel_proto::WireError;

/// Wire error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Code {
    Cancelled = 1,
    Declined = 2,
    Busy = 3,
    NoSpace = 4,
    Permission = 5,
    InvalidPath = 6,
    Disk = 7,
    SourceChanged = 8,
    DigestMismatch = 9,
    Exists = 10,
    Unsupported = 11,
    Protocol = 12,
    Limit = 13,
    Timeout = 14,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CoreError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("crypto: {0}")]
    Crypto(#[from] CryptoError),
    #[error("wire: {0}")]
    Wire(#[from] WireError),
    /// The peer broke the protocol: answer `ERROR(12)` and close.
    #[error("protocol violation: {0}")]
    Violation(&'static str),
    #[error("deadline passed")]
    Deadline,
    #[error("address is not local")]
    NotLocal,
    #[error("closed")]
    Closed,
    #[error("duplicate of a simultaneous dial")]
    Duplicate,
}

impl CoreError {
    /// Disk failures as the wire reports them.
    pub fn disk_code(error: &std::io::Error) -> Code {
        match error.kind() {
            std::io::ErrorKind::PermissionDenied => Code::Permission,
            std::io::ErrorKind::StorageFull => Code::NoSpace,
            _ => Code::Disk,
        }
    }
}
