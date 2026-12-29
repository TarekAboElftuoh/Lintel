//! Canonical Noise prologue: both sides must build identical bytes. The layout
//! is owned by [`Preface::prologue`].

use lintel_proto::{Pattern, Preface, Suite, TransportChannel};

use crate::error::CryptoError;

pub use lintel_proto::message::PROLOGUE_LEN;

/// The PSK slot of `XXpsk3`. Never taken from the wire.
pub(crate) const PSK_INDEX: u8 = 3;

/// Suites one side offers. Bit `n` is the suite whose wire value is `n + 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuiteSet(u16);

impl SuiteSet {
    pub fn of(suites: &[Suite]) -> Self {
        Self(suites.iter().fold(0, |bits, s| bits | Self::bit(*s)))
    }

    /// Refuses bits that name no known suite.
    pub fn from_bits(bits: u16) -> Result<Self, CryptoError> {
        if bits & !Self::of(Suite::ALL).0 == 0 {
            Ok(Self(bits))
        } else {
            Err(CryptoError::Prologue)
        }
    }

    pub fn bits(self) -> u16 {
        self.0
    }

    pub fn contains(self, suite: Suite) -> bool {
        self.0 & Self::bit(suite) != 0
    }

    fn bit(suite: Suite) -> u16 {
        1 << (suite as u8 - 1)
    }
}

/// Everything sent in clear that the handshake must bind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prologue {
    preface: Preface,
    channel: TransportChannel,
}

impl Prologue {
    pub fn new(
        preface: Preface,
        offered: SuiteSet,
        channel: TransportChannel,
    ) -> Result<Self, CryptoError> {
        // The bound bytes come from the preface, so it must agree with the caller.
        let valid = preface.validate().map_err(|_| CryptoError::Prologue)?;
        if valid != channel || preface.offered_suites != offered.bits() {
            return Err(CryptoError::Prologue);
        }
        Ok(Self { preface, channel })
    }

    pub fn pattern(&self) -> Pattern {
        self.preface.pattern
    }

    pub fn channel(&self) -> TransportChannel {
        self.channel
    }

    pub fn session_id(&self) -> &[u8; 16] {
        &self.preface.session_id
    }

    pub fn to_bytes(&self) -> [u8; PROLOGUE_LEN] {
        self.preface.prologue()
    }

    /// Noise protocol name for the selected pattern and suite.
    pub(crate) fn protocol_name(&self) -> &'static str {
        use {Pattern as P, Suite as S};
        match (self.preface.pattern, self.preface.suite) {
            (P::XxPsk3, S::AesGcm) => "Noise_XXpsk3_25519_AESGCM_SHA256",
            (P::XxPsk3, S::ChaChaPoly) => "Noise_XXpsk3_25519_ChaChaPoly_SHA256",
            (P::Xx, S::AesGcm) => "Noise_XX_25519_AESGCM_SHA256",
            (P::Xx, S::ChaChaPoly) => "Noise_XX_25519_ChaChaPoly_SHA256",
            (P::Ik, S::AesGcm) => "Noise_IK_25519_AESGCM_SHA256",
            (P::Ik, S::ChaChaPoly) => "Noise_IK_25519_ChaChaPoly_SHA256",
        }
    }
}
