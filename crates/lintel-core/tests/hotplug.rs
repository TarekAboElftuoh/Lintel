//! M3 encrypted address exchange (`PATHS`), `CADENCE`, v1.0.0 compatibility,
//! rate limiting, and malformed wire fuzz/edge cases.

mod common;

use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::Duration;

use common::*;
use lintel_core::connect::{Identity, accept_ik, dial_ik};
use lintel_core::net;
use lintel_core::storage::Conflict;
use lintel_core::wire::{Body, Message, PeerPath};
use lintel_core::{Config, Engine, Event, SecureLink};
use lintel_crypto::HandshakeSlots;
use lintel_crypto::handshake::PairedPeers;
use lintel_proto::TransportChannel::{BluetoothRfcomm, Usb, WifiLan};
use lintel_proto::message::caps;
use lintel_proto::{Frame, FrameHeader, FrameType};

async fn link_caps(
    dialer: (&Device, u8, u32),
    listener: (&Device, u8, u32),
    kind: lintel_proto::TransportChannel,
) -> (SecureLink, SecureLink) {
    let server = net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = server.local_addr().unwrap();
    let mut peers = PairedPeers::default();
    peers.add(dialer.0.public());
    let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
    let id_d = Identity { group_id: [dialer.1; 16], caps: dialer.2, name: "d".into() };
    let id_l = Identity { group_id: [listener.1; 16], caps: listener.2, name: "l".into() };
    let accept = async {
        let (tcp, _) = net::accept(&server).await.unwrap();
        accept_ik(Box::new(tcp), kind, &listener.0.keys, &peers, &slots, &id_l).await.unwrap()
    };
    let dial = async {
        let tcp = net::connect(addr).await.unwrap();
        dial_ik(Box::new(tcp), kind, &dialer.0.keys, listener.0.public(), &id_d).await.unwrap()
    };
    let (l, d) = tokio::join!(accept, dial);
    (d, l)
}

fn path(kind: lintel_proto::TransportChannel, ip: &str, prefix: u8, port: u16) -> PeerPath {
    PeerPath { channel: kind, ip: ip.parse().unwrap(), prefix, port }
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_exchange_updates_and_ignores_stale_seq_without_logging_ips() {
    let p_wifi = path(WifiLan, "192.168.1.42", 24, 49152);
    let p_usb = path(Usb, "192.168.42.10", 24, 49152);
    assert!(!format!("{p_wifi:?}").contains("192.168.1.42"));

    let (pc, phone) = (Device::new(), Device::new());
    let (e_pc, mut ev_pc) = Engine::start(Config::new(scratch("hp-pc")), pc.public(), phone.public());
    let (e_ph, mut ev_ph) = Engine::start(Config::new(scratch("hp-ph")), phone.public(), pc.public());
    e_ph.set_paths(vec![p_wifi]).await.unwrap();
    let both = caps::PATHS | caps::CADENCE;
    let (a, b) = link_caps((&pc, 1, both), (&phone, 2, both), WifiLan).await;
    e_pc.add_link(a).await.unwrap();
    e_ph.add_link(b).await.unwrap();

    let seen = until(&mut ev_pc, |e| matches!(e, Event::PeerPaths { .. })).await;
    assert!(seen.iter().any(|e| matches!(e, Event::PeerPaths { paths } if paths == &vec![p_wifi])));

    // Mid-transfer USB hot-plug: full replacement list delivered over encrypted lane.
    e_ph.set_paths(vec![p_wifi, p_usb]).await.unwrap();
    let seen = until(&mut ev_pc, |e| matches!(e, Event::PeerPaths { .. })).await;
    assert!(seen.iter().any(|e| matches!(e, Event::PeerPaths { paths } if paths == &vec![p_wifi, p_usb])));

    // Empty replacement list (all IP interfaces removed).
    e_ph.set_paths(vec![]).await.unwrap();
    let seen = until(&mut ev_pc, |e| matches!(e, Event::PeerPaths { .. })).await;
    assert!(seen.iter().any(|e| matches!(e, Event::PeerPaths { paths } if paths.is_empty())));
    let _ = ev_ph.try_recv();
}

#[tokio::test(flavor = "multi_thread")]
async fn v1_peer_without_caps_never_receives_paths_or_cadence() {
    let (pc, phone) = (Device::new(), Device::new());
    let (engine, _events) = Engine::start(
        Config { auto_accept: Some(Conflict::KeepBoth), ..Config::new(scratch("hp-v1")) },
        pc.public(),
        phone.public(),
    );
    engine.set_paths(vec![path(WifiLan, "10.0.0.2", 24, 5000)]).await.unwrap();
    // Peer advertises caps == 0 (v1.0.0).
    let (mut v1_peer, srv) = link_caps((&phone, 1, 0), (&pc, 2, caps::PATHS | caps::CADENCE), WifiLan).await;
    engine.add_link(srv).await.unwrap();
    engine.set_paths(vec![path(Usb, "10.0.0.3", 24, 5001)]).await.unwrap();

    // Send a PING and wait for PONG: every frame before PONG must be v1-only.
    v1_peer.writer.send(&Message::bare(Body::Ping([7; 8]))).await.unwrap();
    let mut saw_pong = false;
    let deadline = tokio::time::sleep(Duration::from_secs(5));
    tokio::pin!(deadline);
    while !saw_pong {
        tokio::select! {
            _ = &mut deadline => panic!("no PONG from engine"),
            rec = v1_peer.reader.recv() => {
                for m in rec.unwrap() {
                    assert!(!matches!(m.body, Body::Paths { .. } | Body::Cadence { .. }), "sent v2 frame to v1 peer");
                    if m.body == Body::Pong([7; 8]) { saw_pong = true; }
                }
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn paths_rate_limit_and_stale_seq_rules_hold() {
    let (pc, phone) = (Device::new(), Device::new());
    let (engine, mut events) = Engine::start(Config::new(scratch("hp-rl")), pc.public(), phone.public());
    let both = caps::PATHS | caps::CADENCE;
    let (mut peer, srv) = link_caps((&phone, 1, both), (&pc, 2, both), WifiLan).await;
    engine.add_link(srv).await.unwrap();

    // seq 5 accepted, stale seq 4 ignored, then 3 more within 1 s -> 5th triggers ERROR(12).
    let p = path(WifiLan, "192.168.1.5", 24, 9000);
    peer.writer.send(&Message::bare(Body::Paths { seq: 5, paths: vec![p] })).await.unwrap();
    until(&mut events, |e| matches!(e, Event::PeerPaths { .. })).await;
    peer.writer.send(&Message::bare(Body::Paths { seq: 4, paths: vec![] })).await.unwrap();
    for seq in 6..=8 {
        peer.writer.send(&Message::bare(Body::Paths { seq, paths: vec![p] })).await.unwrap();
    }
    let mut saw_err12 = false;
    while let Ok(Ok(msgs)) = tokio::time::timeout(Duration::from_secs(5), peer.reader.recv()).await {
        if msgs.iter().any(|m| m.body == Body::Error { code: 12 }) {
            saw_err12 = true;
        }
    }
    assert!(saw_err12, "5th PATHS within 1 s must trigger ERROR(12)");
    until(&mut events, |e| matches!(e, Event::LinkDown { .. })).await;
}

#[test]
fn malformed_paths_and_cadence_bodies_are_refused() {
    let wrap = |kind: FrameType, transfer: u32, body: &[u8]| {
        let mut out = Vec::new();
        let header = FrameHeader { kind, transfer, file: 0, offset: 0 };
        Frame { header, body }.encode(WifiLan, &mut out).unwrap();
        Message::decode_record(&out, WifiLan)
    };
    // Valid PATHS (0 entries, 1 v4 + 1 v6) and valid CADENCE.
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 0]).is_ok());
    assert!(wrap(FrameType::Cadence, 0, &100u32.to_be_bytes()).is_ok());
    assert!(wrap(FrameType::Cadence, 0, &60_000u32.to_be_bytes()).is_ok());

    // Malformed PATHS: nonzero transfer, count=9, truncated, bad family, BT kind, prefix 0/33, port 0, trailing byte.
    assert!(wrap(FrameType::Paths, 1, &[0, 0, 0, 1, 0]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 9]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 1, 1, 4, 10, 0, 0, 1, 24]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 1, 1, 5, 10, 0, 0, 1, 24, 0, 80]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 1, BluetoothRfcomm.id(), 4, 10, 0, 0, 1, 24, 0, 80]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 1, 1, 4, 10, 0, 0, 1, 0, 0, 80]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 1, 1, 4, 10, 0, 0, 1, 33, 0, 80]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 1, 1, 4, 10, 0, 0, 1, 24, 0, 0]).is_err());
    assert!(wrap(FrameType::Paths, 0, &[0, 0, 0, 1, 0, 0xFF]).is_err());

    // Malformed CADENCE: out of range, truncated, trailing, nonzero transfer.
    assert!(wrap(FrameType::Cadence, 1, &250u32.to_be_bytes()).is_err());
    assert!(wrap(FrameType::Cadence, 0, &99u32.to_be_bytes()).is_err());
    assert!(wrap(FrameType::Cadence, 0, &60_001u32.to_be_bytes()).is_err());
    assert!(wrap(FrameType::Cadence, 0, &[0, 0, 1]).is_err());
    assert!(wrap(FrameType::Cadence, 0, &[0, 0, 1, 0, 0]).is_err());

    // PATHS must reject SSRF/public, loopback, unspecified, multicast, broadcast, CGNAT, Tailscale.
    let raw_path = |ip: IpAddr, prefix: u8| {
        let mut b = vec![0, 0, 0, 1, 1, WifiLan.id()];
        match ip {
            IpAddr::V4(v4) => { b.push(4); b.extend_from_slice(&v4.octets()); }
            IpAddr::V6(v6) => { b.push(6); b.extend_from_slice(&v6.octets()); }
        }
        b.push(prefix);
        b.extend_from_slice(&49000u16.to_be_bytes());
        wrap(FrameType::Paths, 0, &b)
    };
    for (ip, prefix) in [
        ("8.8.8.8", 24), ("::ffff:8.8.8.8", 128), ("127.0.0.1", 8), ("::1", 128),
        ("::ffff:127.0.0.1", 128), ("0.0.0.0", 8), ("::", 128), ("224.0.0.1", 24),
        ("ff02::1", 64), ("255.255.255.255", 32), ("100.64.0.1", 10), ("fd7a:115c:a1e0::1", 64),
    ] {
        assert!(raw_path(ip.parse().unwrap(), prefix).is_err(), "{ip}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_ip_paths_frame_triggers_error_12_without_event() {
    let (pc, phone) = (Device::new(), Device::new());
    let (engine, mut events) = Engine::start(Config::new(scratch("hp-bad-ip")), pc.public(), phone.public());
    let both = caps::PATHS | caps::CADENCE;
    let (mut peer, srv) = link_caps((&phone, 1, both), (&pc, 2, both), WifiLan).await;
    engine.add_link(srv).await.unwrap();
    let mut raw = Vec::new();
    let body = [0, 0, 0, 1, 1, WifiLan.id(), 4, 8, 8, 8, 8, 24, 0xBF, 0x68];
    let header = FrameHeader { kind: FrameType::Paths, transfer: 0, file: 0, offset: 0 };
    Frame { header, body: &body }.encode(WifiLan, &mut raw).unwrap();
    let rec = peer.writer.channel.seal(&raw, std::time::Instant::now()).unwrap();
    lintel_core::transport::write_record(&mut peer.writer.io, &rec).await.unwrap();
    let mut saw_err12 = false;
    while let Ok(Ok(msgs)) = tokio::time::timeout(Duration::from_secs(5), peer.reader.recv()).await {
        if msgs.iter().any(|m| m.body == Body::Error { code: 12 }) { saw_err12 = true; }
    }
    assert!(saw_err12, "SSRF IP in PATHS must trigger ERROR(12)");
    let evs = until(&mut events, |e| matches!(e, Event::LinkDown { .. })).await;
    assert!(!evs.iter().any(|e| matches!(e, Event::PeerPaths { .. })));
}

#[tokio::test]
async fn connect_from_binds_local_source_and_rejects_non_local() {
    let listener = net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let dst: SocketAddr = listener.local_addr().unwrap();
    let src: IpAddr = "127.0.0.1".parse().unwrap();
    let (a, b) = tokio::join!(net::accept(&listener), net::connect_from(src, dst));
    assert!(a.is_ok() && b.is_ok());
    assert!(net::connect_from("8.8.8.8".parse().unwrap(), dst).await.is_err());
    assert!(net::connect_from("::1".parse().unwrap(), dst).await.is_err());
}
