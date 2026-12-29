//! Lintel cryptography: Noise handshakes, pairing, and per-channel AEAD. No I/O.
//!
//! The caller moves bytes and supplies `now`. Every handshake and pairing step
//! consumes its state, so a failed step cannot be retried on the same keys.
//!
//! Limit: `snow`'s static, ephemeral and cipher keys are overwritten on drop,
//! but it still keeps unwiped PSKs, chaining keys and stack copies.
#![forbid(unsafe_code)]

pub mod backoff;
pub mod error;
pub mod handshake;
pub mod limits;
pub mod prologue;
mod resolver;
pub mod sas;
pub mod secret;
pub mod transport;

pub use backoff::{Backoff, SourceKey};
pub use error::CryptoError;
pub use handshake::Established;
pub use limits::{HandshakeSlot, HandshakeSlots, PairingMode};
pub use prologue::{Prologue, SuiteSet};
pub use secret::{Secret, StaticKeypair};
pub use transport::{Channel, Limits, Record};
