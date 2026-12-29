//! First-time pairing: two phones' worth of sessions for the code, and a
//! stand-in PC for the QR. One test, as they share the process's pairing mode.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread;
use std::time::{Duration, Instant};

use lintel_core::connect::{Identity, exchange_hello};
use lintel_core::{SecureLink, Transport};
use lintel_crypto::handshake::{QrOffer, QrResponder};
use lintel_crypto::{HandshakeSlots, PairingMode, StaticKeypair};
use lintel_proto::{Pattern, TransportChannel};

use super::support::{bluetooth_open, pump};
use super::{Pair, command, keypair, raw_config, tcp, text, wait_for};
use crate::pairing::wire;
use crate::{poll, session};

/// A session on a pairing screen, and its public key.
fn screen() -> (u64, [u8; 32]) {
    let keys = keypair();
    let both = [keys.private().expose(), keys.public(), &[0; 32]];
    let id = session::start(&raw_config(4, both, &std::env::temp_dir()));
    assert_ne!(id, 0);
    (id, *keys.public())
}

/// `(attempt, state, code)` of the next event 17.
fn sas(id: u64) -> ([u8; 4], u8, String) {
    let event = wait_for(id, 17);
    let attempt = event[..4].try_into().unwrap();
    let code = String::from_utf8(event[12..].to_vec()).unwrap();
    (attempt, event[9], code)
}

fn paired_with(id: u64, key: &[u8; 32]) {
    let event = wait_for(id, 19);
    assert_eq!(&event[4..36], key);
    assert_eq!(&event[38..], b"test");
}

fn compare_and_match(a: (u64, [u8; 32]), b: (u64, [u8; 32])) {
    let (ours, theirs) = (sas(a.0), sas(b.0));
    assert_eq!((ours.1, theirs.1), (1, 1));
    assert_eq!(ours.2, theirs.2, "both screens show one code");
    assert_eq!(ours.2.len(), 7);
    assert!(session::command(a.0, &command(13, &ours.0)));
    assert!(session::command(b.0, &command(13, &theirs.0)));
    paired_with(a.0, &b.1);
    paired_with(b.0, &a.1);
}

fn sas_over_tcp_then_a_mismatch() {
    let (a, b) = (screen(), screen());
    assert!(session::command(b.0, &tcp(2, 1, "127.0.0.1:0")));
    let listening = wait_for(b.0, 13);
    let port = u16::from_be_bytes([listening[4], listening[5]]);
    let dial = tcp(1, 2, &format!("127.0.0.1:{port}"));
    assert!(session::command(a.0, &dial));
    compare_and_match(a, b);

    assert!(session::command(a.0, &dial));
    let (ours, theirs) = (sas(a.0), sas(b.0));
    assert!(session::command(a.0, &command(14, &ours.0)));
    assert_eq!(sas(a.0).1, 2);
    wait_for(a.0, 15);
    let ended = sas(b.0);
    assert_eq!((ended.0, ended.1, theirs.1), (theirs.0, 2, 1));
    session::stop(a.0);
    session::stop(b.0);
}

/// Stopping the listener withdraws the codes on both screens.
fn stop_listening_mid_comparison() {
    let (a, b) = (screen(), screen());
    assert!(session::command(b.0, &tcp(2, 1, "127.0.0.1:0")));
    let listening = wait_for(b.0, 13);
    let port = u16::from_be_bytes([listening[4], listening[5]]);
    assert!(session::command(
        a.0,
        &tcp(1, 2, &format!("127.0.0.1:{port}"))
    ));
    let (ours, theirs) = (sas(a.0), sas(b.0));
    assert!(session::command(b.0, &command(16, &1u32.to_be_bytes())));
    let ended = sas(b.0);
    assert_eq!((ended.0, ended.1), (theirs.0, 2));
    let ended = sas(a.0);
    assert_eq!((ended.0, ended.1), (ours.0, 2));
    session::stop(a.0);
    session::stop(b.0);
}

fn sas_over_bluetooth() {
    let (a, b) = (screen(), screen());
    assert!(session::command(b.0, &bluetooth_open(9, false)));
    assert!(session::command(a.0, &bluetooth_open(9, true)));
    let done = Arc::new(AtomicBool::new(false));
    let pumps = pump(a.0, b.0, 9, &done);
    compare_and_match(a, b);
    done.store(true, SeqCst);
    pumps.into_iter().for_each(|p| p.join().unwrap());
    session::stop(a.0);
    session::stop(b.0);
}

/// The PC's side of one QR pairing.
async fn pc(
    listener: tokio::net::TcpListener,
    keys: StaticKeypair,
    mut offer: QrOffer,
    mut mode: PairingMode,
) -> SecureLink {
    let kind = TransportChannel::WifiLan;
    let mut io: Box<dyn Transport> = Box::new(listener.accept().await.unwrap().0);
    let (prologue, session_id) = wire::preface(&mut io, Pattern::XxPsk3, kind, false)
        .await
        .unwrap();
    let m1 = wire::receive(&mut io).await.unwrap();
    let slot = HandshakeSlots::default().acquire().unwrap();
    let now = Instant::now();
    let (state, m2) =
        QrResponder::start(prologue, &keys, &mut offer, &m1, slot, &mut mode, now).unwrap();
    wire::send(&mut io, &m2).await.unwrap();
    let m3 = wire::receive(&mut io).await.unwrap();
    let done = state.finish(&mut offer, &m3, &mut mode, now).unwrap();
    let me = Identity {
        group_id: [1; 16],
        caps: 0,
        name: "test".into(),
    };
    let (public, phone) = (*keys.public(), done.remote_static);
    exchange_hello(
        io,
        done.channel,
        kind,
        session_id,
        false,
        public,
        phone,
        &me,
    )
    .await
    .unwrap()
}

fn qr() {
    let now = Instant::now();
    let mut mode = PairingMode::default();
    mode.open(now).unwrap();
    let mut offer = QrOffer::new(&mode, now).unwrap();
    let psk = *offer.psk(now).unwrap().expose();
    let keys = keypair();
    let public = *keys.public();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = thread::spawn(move || runtime.block_on(pc(listener, keys, offer, mode)));

    let phone = screen();
    let mut body = 4u32.to_be_bytes().to_vec();
    body.push(1);
    text(&mut body, &addr);
    body.extend_from_slice(&public);
    body.extend_from_slice(&psk);
    assert!(session::command(phone.0, &command(15, &body)));
    paired_with(phone.0, &public);
    assert_eq!(server.join().unwrap().peer_static, phone.1);
    session::stop(phone.0);
}

#[test]
fn a_phone_pairs_from_scratch() {
    qr();
    sas_over_bluetooth();
    sas_over_tcp_then_a_mismatch();
    stop_listening_mid_comparison();
}

/// Only a refusal has counted against us over there, so Kotlin must know which
/// it was. A bare socket stands in for the other device: a real session would
/// remember the failure and delay the tests beside this one.
#[test]
fn a_refusal_is_told_apart_from_nobody_there() {
    let pair = Pair::new("refuse");
    let device = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dial = tcp(1, 7, &device.local_addr().unwrap().to_string());
    assert!(session::command(pair.a, &dial));
    drop(device.accept().unwrap());
    assert_eq!(wait_for(pair.a, 22), [0, 0, 0, 7, 0], "refused, not silent");
    assert_eq!(wait_for(pair.a, 15), 7u32.to_be_bytes());

    // Nobody answers here any more, and nobody counts.
    drop(device);
    let dial = [&dial[..2], &8u32.to_be_bytes(), &dial[6..]].concat();
    assert!(session::command(pair.a, &dial));
    let next = (0..200).find_map(|_| poll::poll(pair.a, Duration::from_millis(100)));
    assert_eq!(
        next.unwrap()[1..],
        [&[15][..], &8u32.to_be_bytes()].concat()
    );
}
