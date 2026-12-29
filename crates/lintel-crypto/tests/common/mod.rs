#![allow(dead_code)]

use std::time::Instant;

use lintel_crypto::handshake::{XxInitiator, XxResponder, XxSession};
use lintel_crypto::{HandshakeSlots, PairingMode, Prologue, StaticKeypair, SuiteSet};
use lintel_proto::{Pattern, Preface, Suite, TransportChannel};

pub fn prologue_with(
    pattern: Pattern,
    suite: Suite,
    offered: &[Suite],
    channel: TransportChannel,
    session: u8,
) -> Prologue {
    let preface = Preface {
        pattern,
        offered_suites: SuiteSet::of(offered).bits(),
        suite,
        channel_type: channel.id(),
        session_id: [session; 16],
    };
    Prologue::new(preface, SuiteSet::of(offered), channel).unwrap()
}

pub fn prologue(pattern: Pattern) -> Prologue {
    let suite = Suite::ChaChaPoly;
    prologue_with(pattern, suite, Suite::ALL, TransportChannel::WifiLan, 7)
}

pub fn keys() -> StaticKeypair {
    StaticKeypair::generate().unwrap()
}

pub fn open_mode() -> PairingMode {
    let mut mode = PairingMode::default();
    mode.open(Instant::now()).unwrap();
    mode
}

/// A finished `XX` handshake: (initiator, responder).
pub fn xx_pair(a: &StaticKeypair, b: &StaticKeypair, now: Instant) -> (XxSession, XxSession) {
    let slots = HandshakeSlots::default();
    let mut mode = open_mode();
    let p = prologue(Pattern::Xx);
    let (init, m1) = XxInitiator::start(p, a, &mode, now).unwrap();
    let slot = slots.acquire().unwrap();
    let (resp, m2) = XxResponder::start(p, b, &m1, slot, &mut mode, now).unwrap();
    let (xi, m3) = init.read(&m2, &mut mode, now).unwrap();
    let xr = resp.finish(&m3, &mut mode, now).unwrap();
    (xi, xr)
}
