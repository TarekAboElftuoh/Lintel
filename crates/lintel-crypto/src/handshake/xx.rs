//! `XX` for first pairing. The result can only be used to compare codes.

use std::time::{Duration, Instant};

use lintel_proto::Pattern;

use super::{Core, Finished, Role};
use crate::error::CryptoError;
use crate::limits::{HandshakeSlot, PairingMode};
use crate::prologue::Prologue;
use crate::secret::StaticKeypair;
use crate::transport::Channel;

/// Time allowed from the end of `XX` to both users confirming the code.
pub const SAS_TTL: Duration = Duration::from_secs(120);

/// A completed `XX` handshake whose peer is **not yet** authenticated.
/// Its fields are private: only [`crate::sas`] can use it.
pub struct XxSession {
    pub(crate) channel: Channel,
    pub(crate) hash: [u8; 32],
    pub(crate) initiator_static: [u8; 32],
    pub(crate) responder_static: [u8; 32],
    pub(crate) initiator: bool,
    deadline: Instant,
    /// Held until the codes are confirmed or the session is dropped.
    _slot: Option<HandshakeSlot>,
}

impl XxSession {
    fn new(done: Finished, initiator: bool, now: Instant) -> Self {
        let (initiator_static, responder_static) = if initiator {
            (done.local, done.remote)
        } else {
            (done.remote, done.local)
        };
        Self {
            channel: done.channel,
            hash: done.hash,
            initiator_static,
            responder_static,
            initiator,
            deadline: now + SAS_TTL,
            _slot: done.slot,
        }
    }

    /// When the caller must drop this session and anything built from it.
    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    pub(crate) fn check_deadline(&self, now: Instant) -> Result<(), CryptoError> {
        if now > self.deadline {
            Err(CryptoError::Deadline)
        } else {
            Ok(())
        }
    }
}

/// Initiator that has sent message 1.
pub struct XxInitiator(Core);

impl XxInitiator {
    pub fn start(
        prologue: Prologue,
        keys: &StaticKeypair,
        mode: &PairingMode,
        now: Instant,
    ) -> Result<(Self, Vec<u8>), CryptoError> {
        mode.require_open_for_new(now)?;
        let role = Role::Initiator;
        let mut core = Core::new(prologue, Pattern::Xx, role, keys, None, None, now)?;
        let message1 = core.write(now)?;
        Ok((Self(core), message1))
    }

    /// Reads message 2 and returns message 3.
    pub fn read(
        mut self,
        message2: &[u8],
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<(XxSession, Vec<u8>), CryptoError> {
        mode.require_open()?;
        let result = (|| {
            self.0.read(message2, now)?;
            self.0.remote_static()?;
            let message3 = self.0.write(now)?;
            Ok((XxSession::new(self.0.finish(now)?, true, now), message3))
        })();
        mode.track(result, now)
    }
}

/// Responder that has sent message 2.
pub struct XxResponder(Core);

impl XxResponder {
    pub fn start(
        prologue: Prologue,
        keys: &StaticKeypair,
        message1: &[u8],
        slot: HandshakeSlot,
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<(Self, Vec<u8>), CryptoError> {
        mode.require_open_for_new(now)?;
        let result = (|| {
            let mut slot = Some(slot);
            let role = Role::Responder(&mut slot);
            let mut core = Core::new(prologue, Pattern::Xx, role, keys, None, None, now)?;
            core.read(message1, now)?;
            let message2 = core.write(now)?;
            Ok((Self(core), message2))
        })();
        mode.track(result, now)
    }

    pub fn finish(
        mut self,
        message3: &[u8],
        mode: &mut PairingMode,
        now: Instant,
    ) -> Result<XxSession, CryptoError> {
        mode.require_open()?;
        let result = (|| {
            self.0.read(message3, now)?;
            Ok(XxSession::new(self.0.finish(now)?, false, now))
        })();
        mode.track(result, now)
    }
}
