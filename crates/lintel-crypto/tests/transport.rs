mod common;

use std::time::{Duration, Instant};

use common::*;
use lintel_crypto::handshake::{QrInitiator, QrOffer, QrResponder};
use lintel_crypto::{CryptoError, Established, HandshakeSlots, Limits, Secret};
use lintel_proto::Pattern;

/// Two authenticated ends of one channel.
fn channels(now: Instant) -> (Established, Established) {
    let (pc, mut mode, slots) = (keys(), open_mode(), HandshakeSlots::default());
    let mut offer = QrOffer::new(&mode, now).unwrap();
    let mut psk = *offer.psk(now).unwrap().expose();
    let p = prologue(Pattern::XxPsk3);
    let pinned = *pc.public();
    let psk = Secret::take_from(&mut psk);
    let (phone, m1) = QrInitiator::start(p, &keys(), psk, pinned, &mode, now).unwrap();
    let slot = slots.acquire().unwrap();
    let (resp, m2) = QrResponder::start(p, &pc, &mut offer, &m1, slot, &mut mode, now).unwrap();
    let (a, m3) = phone.read(&m2, &mut mode, now).unwrap();
    let b = resp.finish(&mut offer, &m3, &mut mode, now).unwrap();
    (a, b)
}

#[test]
fn nonces_count_up_and_a_replay_is_refused() {
    let now = Instant::now();
    let (a, b) = channels(now);
    let first = a.channel.seal(b"one", now).unwrap();
    let second = a.channel.seal(b"two", now).unwrap();
    assert_eq!((first.nonce, second.nonce), (0, 1));
    assert_eq!(b.channel.open(&second, now).unwrap().as_slice(), b"two");
    assert_eq!(b.channel.open(&first, now).unwrap().as_slice(), b"one");
    let replay = b.channel.open(&first, now);
    assert_eq!(replay.err(), Some(CryptoError::Replay));
    assert!(!b.channel.is_closed());
}

#[test]
fn a_forged_record_tears_the_channel_down() {
    let now = Instant::now();
    let (a, b) = channels(now);
    let good = a.channel.seal(b"data", now).unwrap();
    let mut forged = good.clone();
    forged.nonce = 9000;
    assert_eq!(b.channel.open(&forged, now).err(), Some(CryptoError::Auth));
    assert!(b.channel.is_closed());
    assert_eq!(b.channel.open(&good, now).err(), Some(CryptoError::Closed));
    assert_eq!(b.channel.seal(b"x", now).err(), Some(CryptoError::Closed));
}

fn small(change: impl FnOnce(&mut Limits)) -> Limits {
    let mut limits = Limits::default();
    change(&mut limits);
    limits
}

#[test]
fn record_cap_asks_to_rekey_then_stops() {
    let now = Instant::now();
    let (mut a, _) = channels(now);
    a.channel.tighten_limits(small(|l| {
        l.soft_records = 1;
        l.hard_records = 2;
    }));
    assert!(!a.channel.needs_rekey(now));
    a.channel.seal(b"1", now).unwrap();
    assert!(a.channel.needs_rekey(now));
    a.channel.seal(b"2", now).unwrap();
    let third = a.channel.seal(b"3", now);
    assert_eq!(third.err(), Some(CryptoError::CapReached));
    assert!(a.channel.is_closed());
}

#[test]
fn byte_cap_applies_to_both_directions() {
    let now = Instant::now();
    let (mut a, mut b) = channels(now);
    b.channel.tighten_limits(small(|l| {
        l.soft_bytes = 4;
        l.hard_bytes = 8;
    }));
    let six = a.channel.seal(&[0; 6], now).unwrap();
    let more = a.channel.seal(&[0; 6], now).unwrap();
    b.channel.open(&six, now).unwrap();
    assert!(b.channel.needs_rekey(now));
    let over = b.channel.open(&more, now);
    assert_eq!(over.err(), Some(CryptoError::CapReached));
    a.channel.tighten_limits(small(|l| l.hard_bytes = 12));
    let third = a.channel.seal(&[0; 1], now);
    assert_eq!(third.err(), Some(CryptoError::CapReached));
}

#[test]
fn age_cap_asks_to_rekey_then_stops() {
    let now = Instant::now();
    let (a, _) = channels(now);
    let later = now + Duration::from_secs(55 * 60);
    assert!(a.channel.needs_rekey(later));
    assert!(a.channel.seal(b"ok", later).is_ok());
    let hour = now + Duration::from_secs(60 * 60);
    assert_eq!(
        a.channel.seal(b"no", hour).err(),
        Some(CryptoError::CapReached)
    );
}

#[test]
fn defaults_match_the_spec_and_caps_cannot_be_raised() {
    let limits = Limits::default();
    assert_eq!(
        (limits.soft_bytes, limits.hard_bytes),
        (64 << 30, 128 << 30)
    );
    assert_eq!(limits.hard_records, 1 << 24);
    let now = Instant::now();
    let (mut a, _) = channels(now);
    a.channel
        .tighten_limits(small(|l| l.hard_age = Duration::from_secs(1)));
    a.channel.tighten_limits(Limits::default());
    let later = now + Duration::from_secs(2);
    assert_eq!(
        a.channel.seal(b"x", later).err(),
        Some(CryptoError::CapReached)
    );
}

#[test]
fn parallel_sealing_never_repeats_a_nonce() {
    let now = Instant::now();
    let (a, _) = channels(now);
    let channel = &a.channel;
    let mut nonces: Vec<u64> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(move || {
                    (0..200)
                        .map(|_| channel.seal(b"n", now).unwrap().nonce)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    nonces.sort_unstable();
    assert_eq!(nonces, (0..800).collect::<Vec<_>>());
}

#[test]
fn oversized_plaintext_is_refused() {
    let now = Instant::now();
    let (a, b) = channels(now);
    let max = lintel_proto::channel::MAX_PLAINTEXT;
    let big = vec![0; max + 1];
    assert_eq!(a.channel.seal(&big, now).err(), Some(CryptoError::TooLarge));
    let full = a.channel.seal(&big[..max], now).unwrap();
    // Nonce plus ciphertext exactly fills the `u16` record length.
    assert_eq!(8 + full.ciphertext.len(), usize::from(u16::MAX));
    assert_eq!(b.channel.open(&full, now).unwrap().len(), max);
}
