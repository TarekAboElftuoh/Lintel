//! M10 AES-256-GCM hardware cipher negotiation & v1.0.0 ChaCha20-Poly1305 interop.

mod common;

use std::sync::Mutex;

use common::*;
use lintel_core::connect::{Identity, accept_ik, dial_ik, dial_ik_with_suite, local_caps};
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event, net};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair, preferred_suite};
use lintel_proto::TransportChannel::WifiLan;
use lintel_proto::Suite;
use lintel_proto::message::caps;

#[test]
fn preferred_suite_requires_both_peers_aes_hw() {
    assert_eq!(preferred_suite(true, true), Suite::AesGcm);
    assert_eq!(preferred_suite(true, false), Suite::ChaChaPoly);
    assert_eq!(preferred_suite(false, true), Suite::ChaChaPoly);
    assert_eq!(preferred_suite(false, false), Suite::ChaChaPoly);
}

async fn pair_with_suite(
    a: &StaticKeypair,
    b: &StaticKeypair,
    a_id: &Identity,
    b_id: &Identity,
    suite: Suite,
) -> (lintel_core::SecureLink, lintel_core::SecureLink) {
    let server = net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = server.local_addr().unwrap();
    let mut peers = PairedPeers::default();
    peers.add(*a.public());
    let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
    let accept = async {
        let (tcp, _) = net::accept(&server).await.unwrap();
        accept_ik(Box::new(tcp), WifiLan, b, &peers, &slots, b_id).await
    };
    let dial = async {
        let tcp = net::connect(addr).await.unwrap();
        dial_ik_with_suite(Box::new(tcp), WifiLan, a, *b.public(), a_id, suite).await
    };
    let (accepted, dialed) = tokio::join!(accept, dial);
    (dialed.unwrap(), accepted.unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn aes_gcm_round_trip_transfers_file_byte_exact() {
    let dir = scratch("m10-aes-gcm");
    let src = source_tree(&dir, 2 * MIB);
    let inbox = dir.join("in");
    std::fs::create_dir_all(&inbox).unwrap();

    let (a, b) = (StaticKeypair::generate().unwrap(), StaticKeypair::generate().unwrap());
    let a_id = Identity { group_id: [1; 16], caps: caps::AES_HW | caps::PATHS | caps::CADENCE, name: "pc".into() };
    let b_id = Identity { group_id: [2; 16], caps: caps::AES_HW | caps::PATHS | caps::CADENCE, name: "phone".into() };
    assert_eq!(a_id.suite_for(true), Suite::AesGcm);

    let (dialed, accepted) = pair_with_suite(&a, &b, &a_id, &b_id, Suite::AesGcm).await;
    assert_ne!(dialed.peer.caps & caps::AES_HW, 0);
    assert_ne!(accepted.peer.caps & caps::AES_HW, 0);

    let (send, mut sent) = Engine::start(Config::new(dir.join("none")), *a.public(), *b.public());
    let cfg = Config { auto_accept: Some(Conflict::KeepBoth), ..Config::new(inbox.clone()) };
    let (recv, mut got) = Engine::start(cfg, *b.public(), *a.public());
    recv.add_link(accepted).await.unwrap();
    send.add_link(dialed).await.unwrap();

    send.send("aes-test", vec![src]).await.unwrap();
    until(&mut sent, |e| matches!(e, Event::TransferComplete { .. })).await;
    until(&mut got, |e| matches!(e, Event::TransferComplete { .. })).await;
    assert_received(&inbox, 2 * MIB);
}

#[tokio::test(flavor = "multi_thread")]
async fn v2_interop_with_v1_peer_caps_zero_uses_chacha() {
    let dir = scratch("m10-v1-interop");
    let src = source_tree(&dir, MIB);
    let inbox = dir.join("in");
    std::fs::create_dir_all(&inbox).unwrap();

    let (v2, v1) = (StaticKeypair::generate().unwrap(), StaticKeypair::generate().unwrap());
    let v2_id = Identity { group_id: [3; 16], caps: local_caps(), name: "v2".into() };
    let v1_id = Identity { group_id: [4; 16], caps: 0, name: "v1".into() };
    assert_eq!(v2_id.suite_for(false), Suite::ChaChaPoly);

    // v1 dials v2 using ChaChaPoly; v2 learns peer caps == 0.
    let server = net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = server.local_addr().unwrap();
    let mut peers = PairedPeers::default();
    peers.add(*v1.public());
    let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
    let (accepted, dialed) = tokio::join!(
        async {
            let (tcp, _) = net::accept(&server).await.unwrap();
            accept_ik(Box::new(tcp), WifiLan, &v2, &peers, &slots, &v2_id).await
        },
        async {
            let tcp = net::connect(addr).await.unwrap();
            dial_ik(Box::new(tcp), WifiLan, &v1, *v2.public(), &v1_id).await
        }
    );
    let (accepted, dialed) = (accepted.unwrap(), dialed.unwrap());
    assert_eq!(accepted.peer.caps, 0);
    assert_eq!(v2_id.suite_for(accepted.peer.caps & caps::AES_HW != 0), Suite::ChaChaPoly);

    let (send, mut sent) = Engine::start(Config::new(dir.join("none")), *v1.public(), *v2.public());
    let cfg = Config { auto_accept: Some(Conflict::KeepBoth), ..Config::new(inbox.clone()) };
    let (recv, mut got) = Engine::start(cfg, *v2.public(), *v1.public());
    recv.add_link(accepted).await.unwrap();
    send.add_link(dialed).await.unwrap();

    send.send("v1-test", vec![src]).await.unwrap();
    until(&mut sent, |e| matches!(e, Event::TransferComplete { .. })).await;
    until(&mut got, |e| matches!(e, Event::TransferComplete { .. })).await;
    assert_received(&inbox, MIB);
}
