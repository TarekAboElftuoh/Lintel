//! `IK` reconnect between paired devices, with a replay gate.
//!
//! Message 1 can be replayed, so it carries nothing, its ephemeral key is
//! remembered per peer, and the responder cannot send until the initiator has
//! proved it is live with an encrypted `HELLO`.

use std::collections::VecDeque;
use std::time::Instant;

use lintel_proto::{Frame, FrameType, Pattern, TransportChannel};
use subtle::{Choice, ConstantTimeEq};
use zeroize::Zeroizing;

use super::{Core, Established, Role};
use crate::error::CryptoError;
use crate::limits::HandshakeSlot;
use crate::prologue::Prologue;
use crate::secret::StaticKeypair;
use crate::transport::{Channel, Record};

/// Ephemeral keys remembered for each peer.
pub const REPLAY_CAPACITY: usize = 256;
/// `e (32) | encrypted s (48) | tag of the empty payload (16)`.
const MESSAGE1_LEN: usize = 96;

struct Peer {
    static_key: [u8; 32],
    seen: VecDeque<[u8; 32]>,
}

/// Paired peers and their replay caches. Keep one for the whole process.
#[derive(Default)]
pub struct PairedPeers(Vec<Peer>);

impl PairedPeers {
    pub fn add(&mut self, static_key: [u8; 32]) {
        if self.find(&static_key).is_none() {
            self.0.push(Peer {
                static_key,
                seen: VecDeque::new(),
            });
        }
    }

    pub fn remove(&mut self, static_key: &[u8; 32]) {
        self.0.retain(|p| p.static_key != *static_key);
    }

    /// Compares every entry, without stopping at the match.
    fn find(&mut self, key: &[u8; 32]) -> Option<&mut Peer> {
        let mut index = 0usize;
        let mut found = Choice::from(0);
        for (i, peer) in self.0.iter().enumerate() {
            let hit = peer.static_key.ct_eq(key);
            index |= i & 0usize.wrapping_sub(usize::from(hit.unwrap_u8()));
            found |= hit;
        }
        if bool::from(found) {
            self.0.get_mut(index)
        } else {
            None
        }
    }
}

/// When both sides dial at once, both keep the dial of the smaller static key.
pub fn keep_own_dial(local: &[u8; 32], remote: &[u8; 32]) -> bool {
    local < remote
}

/// The start of the first `HELLO` body: `session_id[16] | channel_type u8`.
pub fn hello_binding(session_id: &[u8; 16], channel: TransportChannel) -> [u8; 17] {
    let mut out = [channel.id(); 17];
    out[..16].copy_from_slice(session_id);
    out
}

/// Initiator that has sent message 1. It sends `HELLO` as its first record.
pub struct IkInitiator(Core);

impl IkInitiator {
    pub fn start(
        prologue: Prologue,
        keys: &StaticKeypair,
        peer_static: [u8; 32],
        now: Instant,
    ) -> Result<(Self, Vec<u8>), CryptoError> {
        let remote = Some(&peer_static);
        let role = Role::Initiator;
        let mut core = Core::new(prologue, Pattern::Ik, role, keys, remote, None, now)?;
        let message1 = core.write(now)?;
        Ok((Self(core), message1))
    }

    pub fn read(mut self, message2: &[u8], now: Instant) -> Result<Established, CryptoError> {
        self.0.read(message2, now)?;
        let done = self.0.finish(now)?;
        Ok(Established {
            channel: done.channel,
            remote_static: done.remote,
        })
    }
}

/// Entry point for an incoming `IK` connection.
pub struct IkResponder;

impl IkResponder {
    /// Authenticates message 1, drops replays, and returns message 2.
    pub fn accept(
        prologue: Prologue,
        keys: &StaticKeypair,
        peers: &mut PairedPeers,
        message1: &[u8],
        slot: HandshakeSlot,
        now: Instant,
    ) -> Result<(IkPending, Vec<u8>), CryptoError> {
        let reject = |_| CryptoError::Rejected;
        let ephemeral: [u8; 32] = match message1.first_chunk() {
            Some(e) if message1.len() == MESSAGE1_LEN => *e,
            _ => return Err(CryptoError::Rejected),
        };
        let mut slot = Some(slot);
        let role = Role::Responder(&mut slot);
        let mut core =
            Core::new(prologue, Pattern::Ik, role, keys, None, None, now).map_err(reject)?;
        core.read(message1, now).map_err(reject)?;
        let remote = core.remote_static().map_err(reject)?;
        // Only authenticated messages reach the cache, so junk cannot flush it.
        let peer = peers.find(&remote).ok_or(CryptoError::Rejected)?;
        if peer.seen.contains(&ephemeral) {
            return Err(CryptoError::Rejected);
        }
        if peer.seen.len() >= REPLAY_CAPACITY {
            peer.seen.pop_front();
        }
        peer.seen.push_back(ephemeral);
        let message2 = core.write(now).map_err(reject)?;
        let deadline = core.deadline;
        let done = core.finish(now).map_err(reject)?;
        let pending = IkPending {
            channel: done.channel,
            remote_static: done.remote,
            binding: hello_binding(prologue.session_id(), prologue.channel()),
            transport: prologue.channel(),
            deadline,
            _slot: done.slot,
        };
        Ok((pending, message2))
    }
}

/// A responder channel that can only receive the initiator's `HELLO`.
pub struct IkPending {
    channel: Channel,
    remote_static: [u8; 32],
    binding: [u8; 17],
    transport: TransportChannel,
    deadline: Instant,
    _slot: Option<HandshakeSlot>,
}

impl IkPending {
    /// Opens the first record. Only a matching `HELLO` releases the channel.
    pub fn confirm(
        self,
        record: &Record,
        now: Instant,
    ) -> Result<(Established, Zeroizing<Vec<u8>>), CryptoError> {
        if now > self.deadline {
            return Err(CryptoError::Deadline);
        }
        let plaintext = self.channel.open(record, now)?;
        let (frame, rest) =
            Frame::decode(&plaintext, self.transport).map_err(|_| CryptoError::Protocol)?;
        if frame.header.kind != FrameType::Hello
            || !rest.is_empty()
            || !frame.body.starts_with(&self.binding)
        {
            return Err(CryptoError::Protocol);
        }
        let established = Established {
            channel: self.channel,
            remote_static: self.remote_static,
        };
        Ok((established, plaintext))
    }
}
