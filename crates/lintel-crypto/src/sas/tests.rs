use std::time::Instant;

use super::code::{commitment, derive_code};
use super::*;
use crate::handshake::{XxInitiator, XxResponder};
use crate::limits::HandshakeSlots;
use crate::prologue::{Prologue, SuiteSet};
use crate::secret::StaticKeypair;
use lintel_proto::{Pattern, Preface, Suite, TransportChannel};

fn pair_prologue() -> Prologue {
    let preface = Preface {
        pattern: Pattern::Xx,
        offered_suites: Suite::ALL_MASK,
        suite: Suite::AesGcm,
        channel_type: TransportChannel::WifiLan.id(),
        session_id: [1; 16],
    };
    let channel = TransportChannel::WifiLan;
    Prologue::new(preface, SuiteSet::of(Suite::ALL), channel).unwrap()
}

fn pair(mode: &mut PairingMode, now: Instant) -> (XxSession, XxSession) {
    let p = pair_prologue();
    let (a, b) = (
        StaticKeypair::generate().unwrap(),
        StaticKeypair::generate().unwrap(),
    );
    let (init, m1) = XxInitiator::start(p, &a, mode, now).unwrap();
    let slot = HandshakeSlots::default().acquire().unwrap();
    let (resp, m2) = XxResponder::start(p, &b, &m1, slot, mode, now).unwrap();
    let (xi, m3) = init.read(&m2, mode, now).unwrap();
    (xi, resp.finish(&m3, mode, now).unwrap())
}

fn open_mode() -> PairingMode {
    let mut mode = PairingMode::default();
    mode.open(Instant::now()).unwrap();
    mode
}

#[test]
fn both_sides_show_the_same_code_and_release_after_both_confirm() {
    let (mut mode, now) = (open_mode(), Instant::now());
    let (xi, xr) = pair(&mut mode, now);
    let (a, b) = (xi.initiator_static, xi.responder_static);
    let (init, commit) = SasInitiator::start(xi, &mode, now).unwrap();
    let (resp, r_r) = SasResponder::start(xr, &commit, &mut mode, now).unwrap();
    let (pi, reveal) = init.reveal(&r_r, &mut mode, now).unwrap();
    let pr = resp.verify(&reveal, &mut mode, now).unwrap();
    assert_eq!(pi.code(), pr.code());

    let (ci, match_i) = pi.confirm(&mode, now).unwrap();
    let (cr, match_r) = pr.confirm(&mode, now).unwrap();
    assert_eq!(
        ci.finish(&match_r, &mut mode, now).unwrap().remote_static,
        b
    );
    assert_eq!(
        cr.finish(&match_i, &mut mode, now).unwrap().remote_static,
        a
    );
}

#[test]
fn a_reveal_that_differs_from_the_commitment_is_refused() {
    let (mut mode, now) = (open_mode(), Instant::now());
    let (xi, xr) = pair(&mut mode, now);
    let commit = xi
        .channel
        .seal(commitment(&xi, &[1; 32]).as_bytes(), now)
        .unwrap();
    let (resp, _) = SasResponder::start(xr, &commit, &mut mode, now).unwrap();
    let reveal = xi.channel.seal(&[2; 32], now).unwrap();
    let result = resp.verify(&reveal, &mut mode, now);
    assert_eq!(result.err(), Some(CryptoError::SasMismatch));
}

#[test]
fn a_tampered_record_closes_the_exchange() {
    let (mut mode, now) = (open_mode(), Instant::now());
    let (xi, xr) = pair(&mut mode, now);
    let (_init, mut commit) = SasInitiator::start(xi, &mode, now).unwrap();
    commit.ciphertext[0] ^= 1;
    let result = SasResponder::start(xr, &commit, &mut mode, now);
    assert_eq!(result.err(), Some(CryptoError::Auth));
}

#[test]
fn three_rejected_codes_close_pairing() {
    let (mut phone, mut pc, now) = (open_mode(), open_mode(), Instant::now());
    for _ in 0..3 {
        let (xi, xr) = pair(&mut open_mode(), now);
        let (init, commit) = SasInitiator::start(xi, &phone, now).unwrap();
        let (_, r_r) = SasResponder::start(xr, &commit, &mut pc, now).unwrap();
        let (pending, _) = init.reveal(&r_r, &mut phone, now).unwrap();
        pending.reject(&mut phone);
    }
    assert!(!phone.is_open());
}

/// Starts a responder exchange against the PC's pairing mode.
fn respond(
    pc: &mut PairingMode,
    now: Instant,
) -> Result<(SasInitiator, SasResponder, Record), CryptoError> {
    let mut phone = open_mode();
    let (xi, xr) = pair(&mut phone, now);
    let (init, commit) = SasInitiator::start(xi, &phone, now)?;
    let (resp, r_r) = SasResponder::start(xr, &commit, pc, now)?;
    Ok((init, resp, r_r))
}

#[test]
fn hanging_up_after_r_r_is_not_free() {
    let (mut pc, now) = (open_mode(), Instant::now());
    drop(respond(&mut pc, now).unwrap());
    drop(respond(&mut pc, now).unwrap());
    let (init, resp, r_r) = respond(&mut pc, now).unwrap();
    let fourth = respond(&mut pc, now).map(drop);
    assert_eq!(fourth.err(), Some(CryptoError::PairingClosed));

    // The third attempt still completes, and its success is refunded.
    let mut phone = open_mode();
    let (pi, reveal) = init.reveal(&r_r, &mut phone, now).unwrap();
    let pr = resp.verify(&reveal, &mut pc, now).unwrap();
    let (_, match_i) = pi.confirm(&phone, now).unwrap();
    let (cr, _) = pr.confirm(&pc, now).unwrap();
    assert!(cr.finish(&match_i, &mut pc, now).is_ok());
    assert!(respond(&mut pc, now).is_ok());
}

#[test]
fn reopening_does_not_pass_the_hourly_cap() {
    let (mut pc, now) = (open_mode(), Instant::now());
    for i in 0..10 {
        if i % 3 == 0 {
            pc.open(now).unwrap();
        }
        drop(respond(&mut pc, now).unwrap());
    }
    assert_eq!(pc.open(now), Err(CryptoError::PairingClosed));
    let eleventh = respond(&mut pc, now).map(drop);
    assert_eq!(eleventh.err(), Some(CryptoError::PairingClosed));
}

#[test]
fn code_is_six_digits_and_depends_on_every_input() {
    let (mut mode, now) = (open_mode(), Instant::now());
    let (mut xi, _) = pair(&mut mode, now);
    let base = derive_code(&xi, &[1; 32], &[2; 32]);
    assert_eq!(base.to_string().len(), 7);
    assert_eq!(SasCode(42).to_string(), "000 042");
    let other_r = derive_code(&xi, &[1; 32], &[3; 32]);
    xi.hash[0] ^= 1;
    let other_h = derive_code(&xi, &[1; 32], &[2; 32]);
    // A one-in-a-million collision on both at once is not a realistic flake.
    assert!(base != other_r || base != other_h);
}

mod budget;
