//! Lintel protocol contracts: wire types, limits and validation. No I/O.
//!
//! Every value that arrives from a peer is checked here before it is trusted.
//! There is no legacy plaintext mode.
#![forbid(unsafe_code)]

pub mod channel;
pub mod error;
pub mod frame;
pub mod manifest;
pub mod message;
pub mod path;
pub mod resume;
pub mod secret;

pub use channel::TransportChannel;
pub use error::{ManifestError, PathError, ResumeError, WireError};
pub use frame::{Frame, FrameHeader, record_fits};
pub use manifest::{Entry, EntryKind, Manifest};
pub use message::{FrameType, Pattern, Preface, Suite};
pub use path::RelPath;
pub use resume::{ExtentMap, FileResume, ResumeKey};
pub use secret::{QrSecret, SasNonce, Secret, SessionKey, SessionToken};
