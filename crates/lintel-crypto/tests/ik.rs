mod common;

use std::time::Instant;

use common::*;
use lintel_crypto::handshake::{
    IkInitiator, IkPending, IkResponder, PairedPeers, hello_binding, keep_own_dial,
};
use lintel_crypto::{CryptoError, Established, HandshakeSlots, StaticKeypair};
use lintel_proto::{Frame, FrameHeader, FrameType, Pattern, TransportChannel};

struct Setup {
    phone: StaticKeypair,
    pc: StaticKeypair,
    peers: PairedPeers,
    slots: HandshakeSlots,
    now: Instant,
}

impl Setup {
    fn new() -> Self {
        let phone = keys();
        let mut peers = PairedPeers::default();
        peers.add(*phone.public());
        Self {
            phone,
            pc: keys(),
            peers,
            slots: HandshakeSlots::default(),
            now: Instant::now(),
        }
    }

    fn dial(&self) -> (IkInitiator, Vec<u8>) {
        let p = prologue(Pattern::Ik);
        IkInitiator::start(p, &self.phone, *self.pc.public(), self.now).unwrap()
    }

    fn accept(&mut self, m1: &[u8]) -> Result<(IkPending, Vec<u8>), CryptoError> {
        let slot = self.slots.acquire()?;
        let p = prologue(Pattern::Ik);
        IkResponder::accept(p, &self.pc, &mut self.peers, m1, slot, self.now)
    }

    fn connect(&mut self) -> (Established, IkPending) {
        let (init, m1) = self.dial();
        let (pending, m2) = self.accept(&m1).unwrap();
        (init.read(&m2, self.now).unwrap(), pending)
    }
}

fn frame(kind: FrameType, body: &[u8]) -> Vec<u8> {
    let header = FrameHeader {
        kind,
        transfer: 0,
        file: 0,
        offset: 0,
    };
    let mut out = Vec::new();
    Frame { header, body }
        .encode(TransportChannel::WifiLan, &mut out)
        .unwrap();
    out
}

#[test]
fn hello_releases_the_responder_channel() {
    let mut s = Setup::new();
    let (phone, pending) = s.connect();
    let body = hello_binding(&[7; 16], TransportChannel::WifiLan);
    let hello = phone
        .channel
        .seal(&frame(FrameType::Hello, &body), s.now)
        .unwrap();
    let (pc, _) = pending.confirm(&hello, s.now).unwrap();
    assert_eq!(pc.remote_static, *s.phone.public());
    let reply = pc.channel.seal(b"welcome", s.now).unwrap();
    let opened = phone.channel.open(&reply, s.now).unwrap();
    assert_eq!(opened.as_slice(), b"welcome");
}

#[test]
fn anything_but_a_matching_hello_is_refused() {
    let mut s = Setup::new();
    let good = hello_binding(&[7; 16], TransportChannel::WifiLan);
    let wrong = hello_binding(&[7; 16], TransportChannel::Usb);
    for plaintext in [
        frame(FrameType::Ping, &good),
        frame(FrameType::Hello, &wrong),
        frame(FrameType::Hello, &[]),
        b"junk".to_vec(),
    ] {
        let (phone, pending) = s.connect();
        let record = phone.channel.seal(&plaintext, s.now).unwrap();
        let result = pending.confirm(&record, s.now);
        assert_eq!(result.err(), Some(CryptoError::Protocol));
    }
}

#[test]
fn a_replayed_message_1_is_dropped() {
    let mut s = Setup::new();
    let (_, m1) = s.dial();
    assert!(s.accept(&m1).is_ok());
    assert_eq!(s.accept(&m1).err(), Some(CryptoError::Rejected));
}

#[test]
fn forged_message_1_does_not_enter_the_replay_cache() {
    let mut s = Setup::new();
    let (_, m1) = s.dial();
    let mut forged = m1.clone();
    forged[95] ^= 1;
    assert_eq!(s.accept(&forged).err(), Some(CryptoError::Rejected));
    // Same ephemeral key: the genuine message still gets through.
    assert!(s.accept(&m1).is_ok());
}

#[test]
fn unknown_peers_and_wrong_lengths_get_the_same_error() {
    let mut s = Setup::new();
    let (_, m1) = s.dial();
    let mut long = m1.clone();
    long.push(0);
    assert_eq!(s.accept(&long).err(), Some(CryptoError::Rejected));
    s.peers.remove(s.phone.public());
    assert_eq!(s.accept(&m1).err(), Some(CryptoError::Rejected));
}

#[test]
fn only_eight_handshakes_wait_at_once() {
    let mut s = Setup::new();
    let pending: Vec<_> = (0..8).map(|_| s.connect()).collect();
    assert_eq!(s.slots.acquire().err(), Some(CryptoError::Busy));
    drop(pending);
    assert!(s.slots.acquire().is_ok());
}

#[test]
fn glare_keeps_exactly_one_dial() {
    let (a, b) = ([1; 32], [2; 32]);
    assert!(keep_own_dial(&a, &b));
    assert!(!keep_own_dial(&b, &a));
}
