//! Errors. None carries key material or peer-controlled bytes.
//!
//! An error is for local logging only: on any of them, close the connection
//! without telling the peer why.

/// Why a crypto operation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CryptoError {
    #[error("system random generator failed")]
    Rng,
    #[error("handshake failed")]
    Handshake,
    /// One value for unknown peer, replay and bad message 1, so they look alike.
    #[error("connection rejected")]
    Rejected,
    #[error("selected suite or pattern does not match the offer")]
    Prologue,
    #[error("remote static key does not match the QR code")]
    PinMismatch,
    #[error("QR secret is used up or expired")]
    OfferBurned,
    #[error("pairing mode is closed")]
    PairingClosed,
    #[error("too many handshakes in progress")]
    Busy,
    #[error("handshake deadline passed")]
    Deadline,
    #[error("message is too large")]
    TooLarge,
    #[error("channel is closed")]
    Closed,
    #[error("record failed authentication")]
    Auth,
    #[error("record nonce was already seen or is too old")]
    Replay,
    #[error("key usage limit reached")]
    CapReached,
    #[error("unexpected message")]
    Protocol,
    #[error("verification code commitment does not match")]
    SasMismatch,
}
