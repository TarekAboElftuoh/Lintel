//! Refuses a stored identity that does not hang together.

use std::time::Instant;

use lintel_crypto::handshake::{IkInitiator, IkResponder, PairedPeers};
use lintel_crypto::{HandshakeSlots, Prologue, Secret, StaticKeypair, SuiteSet};
use lintel_proto::{Pattern, Preface, Suite, TransportChannel};

/// Whether `public` is `X25519(private, G)`. No scalar operation is exposed, so
/// an `IK` handshake runs in memory: the responder knows only the claimed key,
/// compares in constant time, and `snow` sends the key it derived itself.
pub fn consistent(keys: &StaticKeypair) -> bool {
    handshake(keys).is_some()
}

fn handshake(keys: &StaticKeypair) -> Option<()> {
    let other = StaticKeypair::generate().ok()?;
    let kind = TransportChannel::WifiLan;
    let preface = Preface {
        pattern: Pattern::Ik,
        offered_suites: Suite::ALL_MASK,
        suite: Suite::ChaChaPoly,
        channel_type: kind.id(),
        session_id: *Secret::<16>::random().ok()?.expose(),
    };
    let offered = SuiteSet::from_bits(preface.offered_suites).ok()?;
    let prologue = Prologue::new(preface, offered, kind).ok()?;
    let now = Instant::now();
    let (_, message) = IkInitiator::start(prologue, keys, *other.public(), now).ok()?;
    let mut peers = PairedPeers::default();
    peers.add(*keys.public());
    let slot = HandshakeSlots::default().acquire().ok()?;
    IkResponder::accept(prologue, &other, &mut peers, &message, slot, now).ok()?;
    Some(())
}
