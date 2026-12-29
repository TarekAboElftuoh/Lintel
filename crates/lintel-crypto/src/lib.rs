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
pub mod vault;

pub use backoff::{Backoff, SourceKey};
pub use error::CryptoError;
pub use handshake::Established;
pub use limits::{HandshakeSlot, HandshakeSlots, PairingMode};
pub use prologue::{Prologue, SuiteSet};
pub use secret::{Secret, StaticKeypair};
pub use transport::{Channel, Limits, Record};

/// True when this CPU has hardware AES-GCM instructions (AES-NI+PCLMULQDQ or ARMv8 AES+PMULL).
pub fn has_aes_hw() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("aes")
            && std::arch::is_x86_feature_detected!("pclmulqdq")
    }
    #[cfg(target_arch = "aarch64")]
    {
        std::arch::is_aarch64_feature_detected!("aes")
            && std::arch::is_aarch64_feature_detected!("pmull")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
    {
        false
    }
}

/// Picks AES-256-GCM only when both endpoints have hardware AES-GCM; else ChaCha20-Poly1305.
pub const fn preferred_suite(local_aes_hw: bool, peer_aes_hw: bool) -> lintel_proto::Suite {
    if local_aes_hw && peer_aes_hw {
        lintel_proto::Suite::AesGcm
    } else {
        lintel_proto::Suite::ChaChaPoly
    }
}
