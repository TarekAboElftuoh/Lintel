mod common;

use std::time::{Duration, Instant};

use common::*;
use lintel_crypto::handshake::{
    HANDSHAKE_DEADLINE, MAX_HANDSHAKE_MESSAGE, XxInitiator, XxResponder,
};
use lintel_crypto::{CryptoError, HandshakeSlots, PairingMode, Prologue, SuiteSet};
use lintel_proto::{Pattern, Preface, Suite, TransportChannel};

/// Runs `XX` with a different prologue on each side; true if it completes.
fn xx_completes(ours: Prologue, theirs: Prologue) -> bool {
    let (a, b, now) = (keys(), keys(), Instant::now());
    let slots = HandshakeSlots::default();
    let mut mode = open_mode();
    let (init, m1) = XxInitiator::start(ours, &a, &mode, now).unwrap();
    let slot = slots.acquire().unwrap();
    let Ok((resp, m2)) = XxResponder::start(theirs, &b, &m1, slot, &mut mode, now) else {
        return false;
    };
    match init.read(&m2, &mut mode, now) {
        Ok((_, m3)) => resp.finish(&m3, &mut mode, now).is_ok(),
        Err(_) => false,
    }
}

#[test]
fn any_prologue_difference_breaks_the_handshake() {
    let all = Suite::ALL;
    let chacha = Suite::ChaChaPoly;
    let lan = TransportChannel::WifiLan;
    let base = prologue_with(Pattern::Xx, chacha, all, lan, 7);
    assert!(xx_completes(base, base));
    let usb = TransportChannel::Usb;
    let downgraded = [
        prologue_with(Pattern::Xx, chacha, &[chacha], lan, 7),
        prologue_with(Pattern::Xx, chacha, all, usb, 7),
        prologue_with(Pattern::Xx, chacha, all, lan, 8),
        prologue_with(Pattern::Xx, Suite::AesGcm, all, lan, 7),
    ];
    for other in downgraded {
        assert!(!xx_completes(base, other));
    }
}

#[test]
fn both_suites_work() {
    for suite in Suite::ALL {
        let p = prologue_with(Pattern::Xx, *suite, Suite::ALL, TransportChannel::Usb, 1);
        assert!(xx_completes(p, p));
    }
}

#[test]
fn prologue_layout_is_fixed() {
    let p = prologue(Pattern::Xx).to_bytes();
    assert_eq!(&p[..9], b"Lintel-v2");
    assert_eq!(&p[9..13], &[0x89, 0x58, 0x46, 0x32]);
    assert_eq!(&p[13..20], &[2, 2, 0, 3, 2, 1, 0]);
    assert_eq!(&p[20..], &[7; 16]);
}

#[test]
fn prologue_refuses_an_unoffered_suite_and_unknown_bits() {
    let preface = Preface {
        pattern: Pattern::Xx,
        offered_suites: Suite::ChaChaPoly.bit(),
        suite: Suite::AesGcm,
        channel_type: TransportChannel::WifiLan.id(),
        session_id: [0; 16],
    };
    let offered = SuiteSet::of(&[Suite::ChaChaPoly]);
    let result = Prologue::new(preface, offered, TransportChannel::WifiLan);
    assert_eq!(result.err(), Some(CryptoError::Prologue));
    assert!(SuiteSet::from_bits(0b100).is_err());
}

#[test]
fn prologue_is_the_prefaces_and_must_agree_with_the_caller() {
    let preface = Preface {
        pattern: Pattern::Xx,
        offered_suites: Suite::ALL_MASK,
        suite: Suite::AesGcm,
        channel_type: TransportChannel::Usb.id(),
        session_id: [3; 16],
    };
    let all = SuiteSet::of(Suite::ALL);
    let ours = Prologue::new(preface, all, TransportChannel::Usb).unwrap();
    assert_eq!(ours.to_bytes(), preface.prologue());
    let other_channel = Prologue::new(preface, all, TransportChannel::WifiLan);
    assert_eq!(other_channel.err(), Some(CryptoError::Prologue));
    let fewer = SuiteSet::of(&[Suite::AesGcm]);
    let other_offer = Prologue::new(preface, fewer, TransportChannel::Usb);
    assert_eq!(other_offer.err(), Some(CryptoError::Prologue));
}

#[test]
fn pairing_must_be_open() {
    let closed = PairingMode::default();
    let result = XxInitiator::start(prologue(Pattern::Xx), &keys(), &closed, Instant::now());
    assert_eq!(result.err(), Some(CryptoError::PairingClosed));
}

#[test]
fn late_or_oversized_messages_are_refused() {
    let (a, now) = (keys(), Instant::now());
    let mut mode = open_mode();
    let p = prologue(Pattern::Xx);
    let (init, _) = XxInitiator::start(p, &a, &mode, now).unwrap();
    let late = now + HANDSHAKE_DEADLINE + Duration::from_millis(1);
    let result = init.read(&[0; 96], &mut mode, late);
    assert_eq!(result.err(), Some(CryptoError::Deadline));

    let (init, _) = XxInitiator::start(p, &a, &mode, now).unwrap();
    let big = vec![0; MAX_HANDSHAKE_MESSAGE + 1];
    let result = init.read(&big, &mut mode, now);
    assert_eq!(result.err(), Some(CryptoError::TooLarge));
}

#[test]
fn a_reflected_identity_is_refused() {
    let (a, now) = (keys(), Instant::now());
    let slots = HandshakeSlots::default();
    let mut mode = open_mode();
    let p = prologue(Pattern::Xx);
    let (init, m1) = XxInitiator::start(p, &a, &mode, now).unwrap();
    let slot = slots.acquire().unwrap();
    let (_resp, m2) = XxResponder::start(p, &a, &m1, slot, &mut mode, now).unwrap();
    assert!(init.read(&m2, &mut mode, now).is_err());
}
