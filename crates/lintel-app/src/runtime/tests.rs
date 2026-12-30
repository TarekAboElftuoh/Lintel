//! Integration tests for engine-to-UI bridging, DPAPI store, QR encoding, and portal lifecycle.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lintel_core::connect::{Identity, accept_ik, dial_ik};
use lintel_core::net::{accept, connect, listen};
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_portal::ApprovalGate;
use lintel_proto::TransportChannel;

use crate::port::{State, UiModel};
use crate::runtime::bridge::apply_core_event;
use crate::runtime::net_if::LocalInterface;
use crate::runtime::pairing::build_qr_payload;
use crate::runtime::portal::{PortalManager, UiApprovalGate};
use crate::runtime::qr::encode_matrix;
use crate::runtime::store::IdentityStore;
use crate::scene::Scene;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn loopback_transfer_bridges_engine_events_to_scene() {
    let dir = std::env::temp_dir().join(format!("lintel-app-test-{}", std::process::id()));
    let inbox = dir.join("inbox");
    let src_dir = dir.join("src");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::create_dir_all(&src_dir).unwrap();
    let payload_path = src_dir.join("sample.bin");
    std::fs::write(&payload_path, vec![0xABu8; 512 * 1024]).unwrap();

    let key_a = StaticKeypair::generate().unwrap();
    let key_b = StaticKeypair::generate().unwrap();
    let id_a = Identity { group_id: [1; 16], caps: 0, name: "PC-A".into() };
    let id_b = Identity { group_id: [2; 16], caps: 0, name: "Phone-B".into() };

    let mut paired_b = PairedPeers::default();
    paired_b.add(*key_a.public());
    let paired_b = Arc::new(Mutex::new(paired_b));
    let slots = Arc::new(HandshakeSlots::default());

    let listener = listen(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).unwrap();
    let addr = listener.local_addr().unwrap();

    let accept_task = {
        let paired_b = paired_b.clone();
        let slots = slots.clone();
        let id_b = id_b.clone();
        let mut priv_b = *key_b.private().expose();
        let key_b_clone = StaticKeypair::from_parts(&mut priv_b, *key_b.public());
        tokio::spawn(async move {
            let (stream, _) = accept(&listener).await.unwrap();
            accept_ik(
                Box::new(stream),
                TransportChannel::WifiLan,
                &key_b_clone,
                &paired_b,
                &slots,
                &id_b,
            )
            .await
            .unwrap()
        })
    };

    let stream_a = connect(addr).await.unwrap();
    let link_a = dial_ik(
        Box::new(stream_a),
        TransportChannel::WifiLan,
        &key_a,
        *key_b.public(),
        &id_a,
    )
    .await
    .unwrap();
    let link_b = accept_task.await.unwrap();

    let cfg_a = Config::new(dir.join("inbox_a"));
    let mut cfg_b = Config::new(inbox.clone());
    cfg_b.auto_accept = Some(Conflict::Replace);

    let (eng_a, mut ev_a) = Engine::start(cfg_a, *key_a.public(), *key_b.public());
    let (eng_b, mut ev_b) = Engine::start(cfg_b, *key_b.public(), *key_a.public());
    eng_a.add_link(link_a).await.unwrap();
    eng_b.add_link(link_b).await.unwrap();

    let mut model = UiModel::default();
    let mut scene = Scene::default();
    model.state = State::Waiting;
    scene.update(&model, false);

    eng_a.send("sample.bin", vec![payload_path]).await.unwrap();

    let mut saw_progress = false;
    let mut saw_done = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !saw_done {
        tokio::select! {
            Some(ev) = ev_a.recv() => {
                if matches!(ev, Event::Progress { done, .. } if done > 0) {
                    saw_progress = true;
                }
                if matches!(ev, Event::TransferComplete { .. }) {
                    saw_done = true;
                }
                apply_core_event(&mut model, &ev);
                scene.update(&model, false);
            }
            Some(_) = ev_b.recv() => {}
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
    }

    assert!(saw_progress, "expected progress updates during transfer");
    assert!(saw_done, "expected TransferComplete");
    assert_eq!(scene.state, State::Done);
    assert!(scene.waves[0] >= 1, "expected optical fibre wave on completion");
    assert!(inbox.join("sample.bin").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn portal_approval_gate_and_lifecycle() {
    let notified = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = notified.clone();
    let gate = Arc::new(UiApprovalGate::new(
        Duration::from_secs(5),
        Arc::new(move || {
            n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }),
    ));

    let gate_bg = gate.clone();
    let handle = std::thread::spawn(move || {
        gate_bg.allow_browser(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)))
    });

    for _ in 0..50 {
        if gate.pending().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (request_id, ip) = gate.pending().unwrap();
    assert_eq!(ip, IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)));
    gate.answer(request_id, true);
    assert!(handle.join().unwrap());
    assert!(gate.pending().is_none());

    // Verify PortalManager refuses loopback (non-LAN) IP cleanly and stops cleanly.
    let inbox = std::env::temp_dir().join("lintel-portal-test-inbox");
    let _ = std::fs::create_dir_all(&inbox);
    let mut mgr = PortalManager::new(inbox.clone(), Arc::new(|| {}));
    assert!(mgr.start(IpAddr::V4(Ipv4Addr::LOCALHOST)).await.is_err());
    if let Some(local_ip) = crate::runtime::net_if::pick_portal_ip() {
        mgr.start(local_ip).await.unwrap();
        let snap = mgr.snapshot();
        assert!(snap.active);
        assert!(snap.url.starts_with("https://"));
        assert!(!snap.fingerprint.is_empty());
        assert!(encode_matrix(snap.url.as_bytes()).is_some());
        mgr.stop();
        assert!(!mgr.is_running());
    }
    let _ = std::fs::remove_dir_all(&inbox);
}

#[test]
fn dpapi_store_protects_keys_and_roundtrips() {
    let path = std::env::temp_dir().join(format!("lintel-vault-test-{}.dpapi", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut store = IdentityStore::load_or_create(path.clone()).unwrap();
    let pub_key = *store.keypair().public();
    let peer_key = [0x5Au8; 32];
    store.upsert_peer(peer_key, "Pixel-Test".into()).unwrap();

    let raw = std::fs::read(&path).unwrap();
    #[cfg(windows)]
    assert!(
        !raw.windows(10).any(|w| w == b"Pixel-Test"),
        "vault on disk must be DPAPI-encrypted, never plaintext"
    );

    let reloaded = IdentityStore::load_or_create(path.clone()).unwrap();
    assert_eq!(*reloaded.keypair().public(), pub_key);
    assert_eq!(reloaded.peers().len(), 1);
    assert_eq!(reloaded.peers()[0].name, "Pixel-Test");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn qr_encoder_handles_xxpsk3_payload() {
    let psk = lintel_crypto::Secret::<32>::random().unwrap();
    let ifaces = vec![LocalInterface {
        ip: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
        prefix: 24,
        channel: crate::port::Channel::Wifi,
        name: "Wi-Fi".into(),
    }];
    let payload = build_qr_payload(&[0x11; 32], &psk, &ifaces, 48_000, None).unwrap();
    let (size, grid) = encode_matrix(&payload).unwrap();
    assert!(size >= 21);
    assert_eq!(grid.len(), size * size);
}
