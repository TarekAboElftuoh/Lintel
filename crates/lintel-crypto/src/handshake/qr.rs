//! `XXpsk3` for QR pairing. The PC shows the code and responds; the phone dials.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use lintel_proto::Pattern;
use subtle::ConstantTimeEq;

use super::{Core, Established, Role};
use crate::error::CryptoError;
use crate::limits::{HandshakeSlot, PairingMode};
use crate::prologue::Prologue;
use crate::secret::{Secret, StaticKeypair};

/// Lifetime of a QR code.
pub const QR_TTL: Duration = Duration::from_secs(120);
/// Failed attempts that use up a QR code.
pub const QR_MAX_FAILURES: u8 = 3;

/// Tells offers apart within this process. Not a secret.
static NEXT_OFFER: AtomicU64 = AtomicU64::new(0);

/// The one-time secret behind one displayed QR code.
pub struct QrOffer {
    id: u64,
    psk: Option<Secret<32>>,
    created: Instant,
    failures: u8,
}

impl QrOffer {
    pub fn new(mode: &PairingMode, now: Instant) -> Result<Self, CryptoError> {
        mode.require_open_for_new(now)?;
        Ok(Self {
            id: NEXT_OFFER.fetch_add(1, Relaxed),
            psk: Some(Secret::random()?),
            created: now,
            failures: 0,
        })
    }

    /// The secret to draw into the QR code, while the offer is still live.
    pub fn psk(&mut self, now: Instant) -> Result<&Secret<32>, CryptoError> {
        if now.saturating_duration_since(self.created) >= QR_TTL {
            self.burn();
        }
        self.psk.as_ref().ok_or(CryptoError::OfferBurned)
    }

    /// Wipes the secret.
    pub fn burn(&mut self) {
        self.psk = None;
    }

    fn fail(&mut self) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= QR_MAX_FAILURES {
            self.burn();
        }
    }
}

/// Phone side, after message 1.
pub struct QrInitiator {
    core: Core,
    pinned: [u8; 32],
}

impl QrInitiator {
    /// Takes `psk` by value: one scan makes one attempt.
    pub fn start(
        prologue: Prologue,
        keys: &StaticKeypair,
        psk: Secret<32>,
        pc_static: [u8; 32],
        mode: &PairingMode,
        now: Instant,
    ) -> Result<(Self, Vec<u8>), CryptoError> {
        mode.require_open_for_new(now)?;
        let psk = Some(psk.expose());
        let role = Role::Initiator;
        let mut core = Core::new(prologue, Pattern::XxPsk3, role, keys, None, psk, now)?;
        let message1 = core.write(now)?;
        let pinned = pc_static;
        Ok((Self { core, pinned }, message1))
    }

    /// Checks the PC key against the QR code before sending message 3.
    pub fn read(
        mut self,
        message2: &[u8],
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<(Established, Vec<u8>), CryptoError> {
        mode.require_open()?;
        let result = (|| {
            self.core.read(message2, now)?;
            let remote = self.core.remote_static()?;
            if !bool::from(remote[..].ct_eq(&self.pinned[..])) {
                return Err(CryptoError::PinMismatch);
            }
            let message3 = self.core.write(now)?;
            let done = self.core.finish(now)?;
            let established = Established {
                channel: done.channel,
                remote_static: done.remote,
            };
            Ok((established, message3))
        })();
        mode.track(result, now)
    }
}

/// PC side, after message 2.
pub struct QrResponder {
    core: Core,
    offer: u64,
}

impl QrResponder {
    pub fn start(
        prologue: Prologue,
        keys: &StaticKeypair,
        offer: &mut QrOffer,
        message1: &[u8],
        slot: HandshakeSlot,
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<(Self, Vec<u8>), CryptoError> {
        mode.require_open_for_new(now)?;
        let id = offer.id;
        let psk = offer.psk(now)?;
        let result = (|| {
            let mut slot = Some(slot);
            let role = Role::Responder(&mut slot);
            let psk = Some(psk.expose());
            let mut core = Core::new(prologue, Pattern::XxPsk3, role, keys, None, psk, now)?;
            core.read(message1, now)?;
            let message2 = core.write(now)?;
            Ok((Self { core, offer: id }, message2))
        })();
        if result.is_err() {
            offer.fail();
        }
        mode.track(result, now)
    }

    /// Verifies message 3 and uses up the offer. Of several handshakes on one
    /// offer, only the first to get here succeeds.
    pub fn finish(
        mut self,
        offer: &mut QrOffer,
        message3: &[u8],
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<Established, CryptoError> {
        mode.require_open()?;
        if offer.id != self.offer {
            return Err(CryptoError::OfferBurned);
        }
        offer.psk(now)?;
        let result = (|| {
            self.core.read(message3, now)?;
            let done = self.core.finish(now)?;
            Ok(Established {
                channel: done.channel,
                remote_static: done.remote,
            })
        })();
        match &result {
            Ok(_) => offer.burn(),
            Err(_) => offer.fail(),
        }
        mode.track(result, now)
    }
}
