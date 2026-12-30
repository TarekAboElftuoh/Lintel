//! Message enums and the clear-text connection preface.
//!
//! Numeric values are assigned here and are wire contract.

use crate::channel::TransportChannel;
use crate::error::WireError;

/// First four bytes of every connection.
pub const MAGIC: [u8; 4] = [0x89, 0x58, 0x46, 0x32];
/// Magic of the removed v1 protocol: recognised only so it can be refused.
const LEGACY_MAGIC: [u8; 4] = *b"TURB";
/// Protocol version.
pub const VERSION: u8 = 2;
/// Domain separation tag prepended to the canonical Noise handshake prologue.
pub const PROLOGUE_DOMAIN: &[u8; 9] = b"Lintel-v2";
/// Encoded preface size:
/// `magic[4] | version | pattern | offered_suites[2] | suite | channel_type | flags | session_id[16]`.
pub const PREFACE_LEN: usize = 27;
/// Canonical Noise handshake prologue size (`PROLOGUE_DOMAIN` + `Preface`).
pub const PROLOGUE_LEN: usize = PROLOGUE_DOMAIN.len() + PREFACE_LEN;

macro_rules! wire_enum {
    ($(#[$doc:meta])* $name:ident, $err:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name { $($variant = $value),+ }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
        }

        impl TryFrom<u8> for $name {
            type Error = WireError;

            fn try_from(v: u8) -> Result<Self, WireError> {
                match v {
                    $($value => Ok(Self::$variant),)+
                    other => Err(WireError::$err(other)),
                }
            }
        }
    };
}

/// Capability bits in `HELLO.caps` (protocol §6).
pub mod caps {
    /// Peer has hardware AES-GCM acceleration.
    pub const AES_HW: u32 = 1 << 0;
    /// Peer understands frame 15 (`PATHS`).
    pub const PATHS: u32 = 1 << 1;
    /// Peer understands frame 16 (`CADENCE`).
    pub const CADENCE: u32 = 1 << 2;
    /// Peer takes a picture of up to 16 MiB in `CLIP`, not only 1 MiB.
    pub const PICTURE: u32 = 1 << 3;
}

wire_enum!(
    /// Kind of frame carried inside an encrypted record.
    FrameType, BadType {
        Hello = 1, Offer = 2, Accept = 3, Decline = 4, Manifest = 5, Range = 6, Ack = 7,
        Credit = 8, Ping = 9, Pong = 10, Abort = 11, Done = 12, Clip = 13, Error = 14,
        Paths = 15, Cadence = 16,
    }
);

wire_enum!(
    /// Noise handshake pattern.
    Pattern, BadPattern { XxPsk3 = 1, Xx = 2, Ik = 3 }
);

wire_enum!(
    /// AEAD suite. Both use X25519 and SHA-256. There is no unencrypted suite.
    Suite, BadSuite { AesGcm = 1, ChaChaPoly = 2 }
);

impl Suite {
    /// Bitmask of all defined cipher suites.
    pub const ALL_MASK: u16 = Self::AesGcm.bit() | Self::ChaChaPoly.bit();

    /// Bit representing this suite in `Preface::offered_suites`.
    pub const fn bit(self) -> u16 {
        1u16 << (self as u8 - 1)
    }
}

/// `magic[4] | version | pattern | offered_suites u16 BE | suite | channel_type | flags | session_id[16]`.
/// Sent in clear, so the crypto layer must bind [`Preface::prologue`] into the handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preface {
    pub pattern: Pattern,
    pub offered_suites: u16,
    pub suite: Suite,
    pub channel_type: u8,
    pub session_id: [u8; 16],
}

impl Preface {
    /// Validates `offered_suites` and `channel_type` against wire rules.
    pub fn validate(&self) -> Result<TransportChannel, WireError> {
        if self.offered_suites == 0
            || (self.offered_suites & !Suite::ALL_MASK) != 0
            || (self.offered_suites & self.suite.bit()) == 0
        {
            return Err(WireError::BadOfferedSuites(self.offered_suites));
        }
        TransportChannel::try_from(self.channel_type)
    }

    pub fn encode(&self) -> [u8; PREFACE_LEN] {
        let mut out = [0u8; PREFACE_LEN];
        out[..4].copy_from_slice(&MAGIC);
        out[4] = VERSION;
        out[5] = self.pattern as u8;
        out[6..8].copy_from_slice(&self.offered_suites.to_be_bytes());
        out[8] = self.suite as u8;
        out[9] = self.channel_type;
        // out[10] is flags (always 0).
        out[11..].copy_from_slice(&self.session_id);
        out
    }

    /// Canonical Noise handshake prologue per security audit §2.1:
    /// `b"Lintel-v2" || encode()`.
    pub fn prologue(&self) -> [u8; PROLOGUE_LEN] {
        let mut out = [0u8; PROLOGUE_LEN];
        out[..PROLOGUE_DOMAIN.len()].copy_from_slice(PROLOGUE_DOMAIN);
        out[PROLOGUE_DOMAIN.len()..].copy_from_slice(&self.encode());
        out
    }

    pub fn decode(input: &[u8]) -> Result<Self, WireError> {
        // Refuse a v1 peer as soon as its magic is visible.
        if input.starts_with(&LEGACY_MAGIC) {
            return Err(WireError::LegacyPeer);
        }
        if input.len() < PREFACE_LEN {
            return Err(WireError::Truncated {
                need: PREFACE_LEN,
                have: input.len(),
            });
        }
        if input.len() > PREFACE_LEN {
            return Err(WireError::TrailingBytes {
                extra: input.len() - PREFACE_LEN,
            });
        }
        if input[..4] != MAGIC {
            return Err(WireError::BadMagic);
        }
        if input[4] != VERSION {
            return Err(WireError::BadVersion(input[4]));
        }
        let pattern = Pattern::try_from(input[5])?;
        let offered_suites = u16::from_be_bytes([input[6], input[7]]);
        let suite = Suite::try_from(input[8])?;
        let channel_type = input[9];
        if input[10] != 0 {
            return Err(WireError::BadFlags(input[10]));
        }
        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&input[11..]);
        let preface = Self {
            pattern,
            offered_suites,
            suite,
            channel_type,
            session_id,
        };
        preface.validate()?;
        Ok(preface)
    }
}
