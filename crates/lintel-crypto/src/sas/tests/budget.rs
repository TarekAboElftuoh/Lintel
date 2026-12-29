//! The initiator's budget, the slot held across SAS and the pairing deadline.

use std::time::{Duration, Instant};

use super::*;
use crate::handshake::SAS_TTL;
use crate::limits::MAX_HANDSHAKES;

/// The initiator reveals `r_I`, then the peer hangs up.
fn reveal_and_drop(phone: &mut PairingMode, now: Instant) -> Result<(), CryptoError> {
    let (xi, xr) = pair(&mut open_mode(), now);
    let (init, commit) = SasInitiator::start(xi, phone, now)?;
    let (_, r_r) = SasResponder::start(xr, &commit, &mut open_mode(), now)?;
    init.reveal(&r_r, phone, now).map(drop)
}

#[test]
fn hanging_up_after_r_i_is_not_free() {
    let (mut phone, now) = (open_mode(), Instant::now());
    for _ in 0..3 {
        reveal_and_drop(&mut phone, now).unwrap();
    }
    let fourth = reveal_and_drop(&mut phone, now);
    assert_eq!(fourth, Err(CryptoError::PairingClosed));
}

#[test]
fn a_bad_reveal_on_the_last_attempt_closes_pairing() {
    let (mut pc, now) = (open_mode(), Instant::now());
    for _ in 0..2 {
        drop(respond(&mut pc, now).unwrap());
    }
    let (_, resp, mut record) = respond(&mut pc, now).unwrap();
    record.ciphertext[0] ^= 1;
    assert!(resp.verify(&record, &mut pc, now).is_err());
    assert!(!pc.is_open());
}

#[test]
fn a_parked_session_holds_its_slot_and_expires() {
    let (mut mode, now) = (open_mode(), Instant::now());
    let slots = HandshakeSlots::default();
    let p = pair_prologue();
    let keys = || StaticKeypair::generate().unwrap();
    let (a, b) = (keys(), keys());
    let parked: Vec<_> = (0..MAX_HANDSHAKES)
        .map(|_| {
            let (init, m1) = XxInitiator::start(p, &a, &mode, now).unwrap();
            let slot = slots.acquire().unwrap();
            let (resp, m2) = XxResponder::start(p, &b, &m1, slot, &mut mode, now).unwrap();
            let (_, m3) = init.read(&m2, &mut mode, now).unwrap();
            resp.finish(&m3, &mut mode, now).unwrap()
        })
        .collect();
    assert_eq!(slots.acquire().err(), Some(CryptoError::Busy));
    assert_eq!(parked[0].deadline(), now + SAS_TTL);
    drop(parked);
    assert!(slots.acquire().is_ok());

    let (xi, _) = pair(&mut mode, now);
    let late = now + SAS_TTL + Duration::from_millis(1);
    let result = SasInitiator::start(xi, &mode, late).map(drop);
    assert_eq!(result, Err(CryptoError::Deadline));
}
