mod common;

use std::time::Instant;

use common::*;
use lintel_crypto::handshake::{QR_TTL, QrInitiator, QrOffer, QrResponder};
use lintel_crypto::{CryptoError, HandshakeSlots, PairingMode, Secret, StaticKeypair};
use lintel_proto::Pattern;

struct Pc {
    keys: StaticKeypair,
    slots: HandshakeSlots,
    mode: PairingMode,
    offer: QrOffer,
    now: Instant,
}

impl Pc {
    fn new() -> Self {
        let (mode, now) = (open_mode(), Instant::now());
        let offer = QrOffer::new(&mode, now).unwrap();
        Self {
            keys: keys(),
            slots: HandshakeSlots::default(),
            mode,
            offer,
            now,
        }
    }

    /// The secret as a phone would read it from the QR code.
    fn scan(&mut self) -> Secret<32> {
        let mut bytes = *self.offer.psk(self.now).unwrap().expose();
        Secret::take_from(&mut bytes)
    }

    /// Runs messages 1 and 2; returns both sides and message 3.
    fn dial(&mut self, psk: Secret<32>) -> (QrResponder, Vec<u8>) {
        let p = prologue(Pattern::XxPsk3);
        let pinned = *self.keys.public();
        let (phone, m1) =
            QrInitiator::start(p, &keys(), psk, pinned, &self.mode, self.now).unwrap();
        let slot = self.slots.acquire().unwrap();
        let (pc, m2) = QrResponder::start(
            p,
            &self.keys,
            &mut self.offer,
            &m1,
            slot,
            &mut self.mode,
            self.now,
        )
        .unwrap();
        let (_, m3) = phone.read(&m2, &mut self.mode, self.now).unwrap();
        (pc, m3)
    }

    fn finish(&mut self, pc: QrResponder, m3: &[u8]) -> Result<(), CryptoError> {
        pc.finish(&mut self.offer, m3, &mut self.mode, self.now)
            .map(drop)
    }
}

#[test]
fn first_success_burns_the_secret_for_a_concurrent_handshake() {
    let mut pc = Pc::new();
    let (first, second) = (pc.scan(), pc.scan());
    let (a, a3) = pc.dial(first);
    let (b, b3) = pc.dial(second);
    assert_eq!(pc.finish(a, &a3), Ok(()));
    assert_eq!(pc.finish(b, &b3), Err(CryptoError::OfferBurned));
    assert!(pc.offer.psk(pc.now).is_err());
}

#[test]
fn three_wrong_secrets_burn_the_offer() {
    let mut pc = Pc::new();
    for attempt in 0..3 {
        pc.mode.open(pc.now).unwrap();
        assert!(pc.offer.psk(pc.now).is_ok(), "burned after {attempt}");
        let (resp, m3) = pc.dial(Secret::random().unwrap());
        assert_eq!(pc.finish(resp, &m3), Err(CryptoError::Handshake));
    }
    assert_eq!(pc.offer.psk(pc.now).err(), Some(CryptoError::OfferBurned));
}

#[test]
fn the_offer_expires_even_mid_handshake() {
    let mut pc = Pc::new();
    pc.offer = QrOffer::new(&pc.mode, pc.now).unwrap();
    let psk = pc.scan();
    let (resp, m3) = pc.dial(psk);
    let late = pc.now + QR_TTL;
    let result = resp.finish(&mut pc.offer, &m3, &mut pc.mode, late);
    assert_eq!(result.err(), Some(CryptoError::OfferBurned));
}

#[test]
fn a_handshake_cannot_redeem_a_newer_offer() {
    let mut pc = Pc::new();
    let psk = pc.scan();
    let (resp, m3) = pc.dial(psk);
    pc.offer = QrOffer::new(&pc.mode, pc.now).unwrap();
    assert_eq!(pc.finish(resp, &m3), Err(CryptoError::OfferBurned));
    assert!(pc.offer.psk(pc.now).is_ok());
}

#[test]
fn the_phone_stops_on_a_wrong_pc_key() {
    let mut pc = Pc::new();
    let psk = pc.scan();
    let p = prologue(Pattern::XxPsk3);
    let wrong = *keys().public();
    let (phone, m1) = QrInitiator::start(p, &keys(), psk, wrong, &pc.mode, pc.now).unwrap();
    let slot = pc.slots.acquire().unwrap();
    let (_, m2) =
        QrResponder::start(p, &pc.keys, &mut pc.offer, &m1, slot, &mut pc.mode, pc.now).unwrap();
    let result = phone.read(&m2, &mut pc.mode, pc.now);
    assert_eq!(result.err(), Some(CryptoError::PinMismatch));
}
