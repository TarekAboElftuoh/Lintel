//! Noise handshakes. Payloads are always empty and messages at most 4 KiB.

mod ik;
mod qr;
mod xx;

use std::time::{Duration, Instant};

use lintel_proto::Pattern;
use snow::{Builder, HandshakeState};

use crate::error::CryptoError;
use crate::limits::HandshakeSlot;
use crate::prologue::{PSK_INDEX, Prologue};
use crate::resolver;
use crate::secret::StaticKeypair;
use crate::transport::Channel;

pub use ik::{
    IkInitiator, IkPending, IkResponder, PairedPeers, REPLAY_CAPACITY, hello_binding, keep_own_dial,
};
pub use qr::{QR_MAX_FAILURES, QR_TTL, QrInitiator, QrOffer, QrResponder};
pub use xx::{SAS_TTL, XxInitiator, XxResponder, XxSession};

/// Largest handshake message accepted before authentication.
pub const MAX_HANDSHAKE_MESSAGE: usize = 4096;
/// Time allowed from the first to the last handshake message.
pub const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(5);

/// A channel whose peer is authenticated (`IK` initiator, or QR pairing).
pub struct Established {
    pub channel: Channel,
    pub remote_static: [u8; 32],
}

enum Role<'a> {
    Initiator,
    Responder(&'a mut Option<HandshakeSlot>),
}

struct Core {
    state: HandshakeState,
    prologue: Prologue,
    local_public: [u8; 32],
    deadline: Instant,
    slot: Option<HandshakeSlot>,
}

struct Finished {
    channel: Channel,
    hash: [u8; 32],
    remote: [u8; 32],
    local: [u8; 32],
    slot: Option<HandshakeSlot>,
}

impl Core {
    fn new(
        prologue: Prologue,
        pattern: Pattern,
        role: Role<'_>,
        keys: &StaticKeypair,
        remote: Option<&[u8; 32]>,
        psk: Option<&[u8; 32]>,
        now: Instant,
    ) -> Result<Self, CryptoError> {
        let failed = |_| CryptoError::Handshake;
        if prologue.pattern() != pattern {
            return Err(CryptoError::Prologue);
        }
        if remote == Some(keys.public()) {
            return Err(CryptoError::Handshake);
        }
        let bytes = prologue.to_bytes();
        let params = prologue.protocol_name().parse().map_err(failed)?;
        let mut builder = Builder::with_resolver(params, resolver::zeroizing())
            .prologue(&bytes)
            .map_err(failed)?
            .local_private_key(keys.private().expose())
            .map_err(failed)?;
        if let Some(remote) = remote {
            builder = builder.remote_public_key(remote).map_err(failed)?;
        }
        if let Some(psk) = psk {
            builder = builder.psk(PSK_INDEX, psk).map_err(failed)?;
        }
        let (state, slot) = match role {
            Role::Initiator => (builder.build_initiator(), None),
            Role::Responder(slot) => (builder.build_responder(), slot.take()),
        };
        Ok(Self {
            state: state.map_err(failed)?,
            prologue,
            local_public: *keys.public(),
            deadline: now + HANDSHAKE_DEADLINE,
            slot,
        })
    }

    fn check_deadline(&self, now: Instant) -> Result<(), CryptoError> {
        if now > self.deadline {
            Err(CryptoError::Deadline)
        } else {
            Ok(())
        }
    }

    fn write(&mut self, now: Instant) -> Result<Vec<u8>, CryptoError> {
        self.check_deadline(now)?;
        let mut out = vec![0u8; MAX_HANDSHAKE_MESSAGE];
        let n = self
            .state
            .write_message(&[], &mut out)
            .map_err(|_| CryptoError::Handshake)?;
        out.truncate(n);
        Ok(out)
    }

    fn read(&mut self, message: &[u8], now: Instant) -> Result<(), CryptoError> {
        self.check_deadline(now)?;
        if message.len() > MAX_HANDSHAKE_MESSAGE {
            return Err(CryptoError::TooLarge);
        }
        let mut payload = [0u8; MAX_HANDSHAKE_MESSAGE];
        match self.state.read_message(message, &mut payload) {
            Ok(0) => Ok(()),
            _ => Err(CryptoError::Handshake),
        }
    }

    /// The peer's static key, refused if it is our own (reflection).
    fn remote_static(&self) -> Result<[u8; 32], CryptoError> {
        let remote: [u8; 32] = self
            .state
            .get_remote_static()
            .and_then(|k| k.try_into().ok())
            .ok_or(CryptoError::Handshake)?;
        if remote == self.local_public {
            return Err(CryptoError::Handshake);
        }
        Ok(remote)
    }

    fn finish(self, now: Instant) -> Result<Finished, CryptoError> {
        let remote = self.remote_static()?;
        let hash = self
            .state
            .get_handshake_hash()
            .try_into()
            .map_err(|_| CryptoError::Handshake)?;
        let transport = self
            .state
            .into_stateless_transport_mode()
            .map_err(|_| CryptoError::Handshake)?;
        Ok(Finished {
            channel: Channel::new(transport, self.prologue.channel(), now),
            hash,
            remote,
            local: self.local_public,
            slot: self.slot,
        })
    }
}
