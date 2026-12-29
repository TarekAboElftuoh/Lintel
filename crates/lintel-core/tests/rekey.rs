//! A lane whose keys really run out: the soft cap asks for a new one in time,
//! and the transfer never notices.

mod common;

use std::sync::Mutex;
use std::time::Instant;

use common::*;
use lintel_core::connect::{accept_ik, exchange_hello};
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event, SecureLink, Transport, net};
use lintel_crypto::handshake::{IkInitiator, PairedPeers};
use lintel_crypto::transport::Limits;
use lintel_crypto::{HandshakeSlots, Prologue, SuiteSet};
use lintel_proto::TransportChannel::WifiLan;
use lintel_proto::{Pattern, Preface, Suite};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const BIG: u64 = 24 * MIB;
const SOFT: u64 = 4 * MIB;
const HARD: u64 = 16 * MIB;

/// As `dial_ik`, with keys that last for `HARD` bytes instead of 128 GiB.
async fn short_lived(pc: &Device, phone: &Device) -> (SecureLink, SecureLink) {
    let server = net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = server.local_addr().unwrap();
    let mut peers = PairedPeers::default();
    peers.add(pc.public());
    let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
    let (me, them) = (pc.identity(1), phone.identity(2));
    let accept = async {
        let (tcp, _) = net::accept(&server).await.unwrap();
        let io = Box::new(tcp);
        accept_ik(io, WifiLan, &phone.keys, &peers, &slots, &them).await
    };
    let dial = async {
        let mut io: Box<dyn Transport> = Box::new(net::connect(address).await.unwrap());
        let preface = Preface {
            pattern: Pattern::Ik,
            offered_suites: Suite::ALL_MASK,
            suite: Suite::ChaChaPoly,
            channel_type: WifiLan.id(),
            session_id: [9; 16],
        };
        io.write_all(&preface.encode()).await.unwrap();
        let offered = SuiteSet::from_bits(preface.offered_suites).unwrap();
        let prologue = Prologue::new(preface, offered, WifiLan).unwrap();
        let (state, m1) =
            IkInitiator::start(prologue, &pc.keys, phone.public(), Instant::now()).unwrap();
        io.write_u16(m1.len() as u16).await.unwrap();
        io.write_all(&m1).await.unwrap();
        let mut m2 = vec![0; usize::from(io.read_u16().await.unwrap())];
        io.read_exact(&mut m2).await.unwrap();
        let mut channel = state.read(&m2, Instant::now()).unwrap().channel;
        channel.tighten_limits(Limits {
            soft_bytes: SOFT,
            hard_bytes: HARD,
            ..Limits::default()
        });
        let (ours, theirs) = (pc.public(), phone.public());
        exchange_hello(io, channel, WifiLan, [9; 16], true, ours, theirs, &me).await
    };
    let (accepted, dialed) = tokio::join!(accept, dial);
    (dialed.unwrap(), accepted.unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lane_is_renewed_before_its_keys_run_out() {
    let dir = scratch("rekey");
    let src = source_tree(&dir, BIG);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config {
        rate_limit: Some(10 * MIB),
        ..Config::new(dir.join("none"))
    };
    let (send, mut sent) = Engine::start(config, pc.public(), phone.public());
    let config = Config {
        auto_accept: Some(Conflict::KeepBoth),
        ..Config::new(dir.join("in"))
    };
    let (recv, mut got) = Engine::start(config, phone.public(), pc.public());
    let (a, b) = short_lived(&pc, &phone).await;
    recv.add_link(b).await.unwrap();
    let old = send.add_link(a).await.unwrap();
    send.send("t", vec![src]).await.unwrap();

    // Without a renewal the file could not get past `HARD` bytes.
    let asked = |e: &Event| matches!(e, Event::RekeyNeeded { link, .. } if *link == old);
    let before = until(&mut sent, asked).await;
    let down = |e: &Event| matches!(e, Event::LinkDown { .. });
    assert!(
        !before.iter().any(down),
        "asked while the lane still worked"
    );
    let (a, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();

    let end = |e: &Event| {
        matches!(
            e,
            Event::TransferComplete { .. } | Event::TransferFailed { .. }
        )
    };
    let after = until(&mut sent, end).await;
    assert!(matches!(after.last(), Some(Event::TransferComplete { .. })));
    assert_eq!(after.iter().filter(|e| down(e)).count(), 1, "only the swap");
    until(&mut got, end).await;
    assert_received(&dir.join("in"), BIG);
}
