//! Regressions for the vault, discovery, listener, adapter and portal rules.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lintel_core::net::listen;
use lintel_crypto::limits::MAX_HANDSHAKES;
use lintel_portal::ApprovalGate;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::sync::mpsc;

use crate::Sheet;
use crate::port::{Alert, Channel, Command};
use crate::runtime::actor::RuntimeActor;
use crate::runtime::discovery::{MAX_IDS_PER_IP, MAX_PEERS, PeerTable};
use crate::runtime::net_if::{LocalInterface, eligible, pick_portal_ip};
use crate::runtime::portal::UiApprovalGate;
use crate::runtime::store::IdentityStore;
use crate::runtime::tests_routing::{actor, temp};

#[tokio::test(flavor = "multi_thread")]
async fn damaged_vault_is_reported_and_never_overwritten() {
    let dir = temp("vault");
    let path = dir.join("vault.dpapi");
    std::fs::write(&path, b"damaged").unwrap();
    assert!(IdentityStore::load_or_create(path.clone()).is_err());
    // Unreadable (here: a directory) is not "missing" either.
    assert!(IdentityStore::load_or_create(dir.clone()).is_err());

    let shared = Arc::new(Mutex::default());
    let (tx, rx) = mpsc::unbounded_channel();
    drop(tx);
    RuntimeActor::run(path.clone(), dir.clone(), shared.clone(), Arc::new(|| {}), rx).await;
    let alert = shared.lock().map(|m: std::sync::MutexGuard<'_, crate::port::UiModel>| {
        m.live.as_ref().and_then(|l| l.alert.clone())
    });
    assert!(matches!(alert, Ok(Some(Alert::VaultUnreadable(_)))));
    assert_eq!(std::fs::read(&path).unwrap(), b"damaged");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn beacon_flood_stays_bounded() {
    let mut table = PeerTable::default();
    let now = Instant::now();
    let addr = |n: u32| SocketAddr::new(IpAddr::V4(Ipv4Addr::from(0xC0A8_0000 + n)), 9);
    let id = |n: u32| {
        let mut out = [0u8; 16];
        out[..4].copy_from_slice(&n.to_be_bytes());
        out
    };
    for n in 0..100 {
        table.observe(id(n), addr(1), Channel::Wifi, now);
    }
    assert_eq!(table.peers().len(), MAX_IDS_PER_IP);
    for n in 100..5000 {
        table.observe(id(n), addr(n), Channel::Wifi, now);
    }
    assert_eq!(table.peers().len(), MAX_PEERS);
    assert_eq!(table.peers()[0].ephemeral_id, id(0), "first seen keeps its row");
    assert!(table.expire(now + Duration::from_secs(60)) && table.peers().is_empty());
}

#[test]
fn only_physical_lan_adapters_and_their_subnets_qualify() {
    assert!(eligible(6, true, "Ethernet", "Intel Ethernet"));
    assert!(eligible(71, false, "Local Area Connection* 2", "Microsoft Wi-Fi Direct Virtual Adapter"));
    assert!(eligible(6, false, "Ethernet 3", "Remote NDIS based Internet Sharing Device"));
    // Built-in VPN (PPP), tunnel, and a software adapter the user named "USB".
    assert!(!eligible(23, false, "Work", "WAN Miniport (IKEv2)"));
    assert!(!eligible(131, true, "x", "x"));
    assert!(!eligible(6, false, "USB", "Virtual Ethernet Adapter"));
    let lan = iface([192, 168, 1, 10], 24);
    assert!(lan.on_link("192.168.1.200".parse().unwrap()));
    assert!(!lan.on_link("192.168.2.200".parse().unwrap()));
    assert!(!lan.on_link("10.0.0.1".parse().unwrap()));
    // Reject self-IP, loopback, IPv4 network (host == 0), and subnet broadcast (host == all-1s).
    for bad in [
        "192.168.1.10", "::ffff:192.168.1.10", "127.0.0.1", "::1",
        "::ffff:127.0.0.1", "192.168.1.0", "192.168.1.255",
    ] {
        assert!(!lan.on_link(bad.parse().unwrap()), "{bad}");
    }
    // RFC 3021 /31 point-to-point allows the other address, still rejects self.
    let p2p = iface([192, 168, 1, 10], 31);
    assert!(p2p.on_link("192.168.1.11".parse().unwrap()));
    assert!(!p2p.on_link("192.168.1.10".parse().unwrap()));
}

fn iface(ip: [u8; 4], prefix: u8) -> LocalInterface {
    LocalInterface { ip: ip.into(), prefix, channel: Channel::Wifi, name: "t".into() }
}

/// True if the server closes the connection promptly.
async fn dropped(stream: &mut TcpStream) -> bool {
    let read = tokio::time::timeout(Duration::from_secs(1), stream.read_u8()).await;
    matches!(read, Ok(Err(_)))
}

#[tokio::test(flavor = "multi_thread")]
async fn listener_caps_idle_sockets_and_drops_off_link_peers() {
    let (a, _rx, dir) = actor("listen", &[]);
    for (subnet, expect_extra_only) in [([127, 0, 0, 1], true), ([10, 9, 9, 9], false)] {
        let listener = listen("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let (_stop, stopped) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(crate::runtime::listen::serve(
            listener, iface(subnet, 8), a.ctx.clone(), a.link_tx.clone(), a.sas_tx.clone(), stopped,
        ));
        let mut held = Vec::new();
        if expect_extra_only {
            for _ in 0..MAX_HANDSHAKES {
                held.push(TcpStream::connect(addr).await.unwrap());
            }
        }
        let mut extra = TcpStream::connect(addr).await.unwrap();
        assert!(dropped(&mut extra).await);
        server.abort();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn approval_answers_only_the_request_it_names() {
    let gate = Arc::new(UiApprovalGate::new(Duration::from_secs(5), Arc::new(|| {})));
    let ask = |last| {
        let gate = gate.clone();
        std::thread::spawn(move || gate.allow_browser(Ipv4Addr::new(192, 168, 1, last).into()))
    };
    let next = |after: u64| loop {
        match gate.pending() {
            Some((id, _)) if id != after => break id,
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    let first = ask(1);
    let first_id = next(0);
    let second = ask(2);
    gate.answer(first_id + 1000, true);
    gate.answer(first_id, true);
    assert!(gate.pending().is_none_or(|(id, _)| id != first_id), "answered means gone");
    assert!(first.join().unwrap());
    let second_id = next(first_id);
    gate.answer(first_id, true);
    gate.answer(second_id, false);
    assert!(!second.join().unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn answering_never_closes_the_portal_or_sas_sheet() {
    let allow = Command::PortalAnswer { request_id: 1, allow: true };
    assert!(!allow.closes_sheet());
    assert!(!Command::SasAnswer { attempt_id: 1, matched: true }.closes_sheet());
    let (mut a, _rx, dir) = actor("portal", &[]);
    a.on_sheet_changed(Sheet::Portal).await;
    // Needs a real LAN address; the sheet rule above holds regardless.
    assert!(!a.portal.is_running(), "this PC's own page is the second choice");
    a.on_command(Command::LocalPage(true)).await;
    if pick_portal_ip().is_some() {
        a.on_command(allow).await;
        assert!(a.portal.is_running());
    }
    a.portal.stop();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn directed_broadcast_targets_subnet_never_global_or_p2p() {
    use crate::runtime::discovery_run::directed_broadcast;
    assert_eq!(directed_broadcast(Ipv4Addr::new(192, 168, 100, 2), 24), Some(Ipv4Addr::new(192, 168, 100, 255)));
    assert_eq!(directed_broadcast(Ipv4Addr::new(172, 26, 144, 1), 20), Some(Ipv4Addr::new(172, 26, 159, 255)));
    assert_eq!(directed_broadcast(Ipv4Addr::new(10, 0, 1, 5), 16), Some(Ipv4Addr::new(10, 0, 255, 255)));
    assert_eq!(directed_broadcast(Ipv4Addr::new(192, 168, 1, 1), 31), None);
    assert_eq!(directed_broadcast(Ipv4Addr::new(192, 168, 1, 1), 32), None);
    assert_eq!(directed_broadcast(Ipv4Addr::new(192, 168, 1, 1), 0), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_connect_cancel_reconnect_and_stale_endpoint_recovery() {
    use crate::runtime::lanes::{Lanes, Outcome, Peer, Who};
    use std::collections::HashMap;

    let (mut a, mut rx, dir) = actor("reconnect", &[]);
    let closed = listen("127.0.0.1:0".parse().unwrap()).unwrap().local_addr().unwrap();
    a.ifaces = vec![LocalInterface { ip: closed.ip(), prefix: 8, channel: Channel::Wifi, name: "lo".into() }];

    for round in 0..3u8 {
        a.on_sheet_changed(Sheet::Connect).await;
        // Stale nearby id (vanished before click) must show Unreachable instead of hanging blank.
        a.on_command(Command::PairWith { nearby_id: [0xEE; 16] }).await;
        assert_eq!(a.sas.as_ref().map(|s| s.phase), Some(3), "round {round} stale");
        a.on_sheet_changed(Sheet::None).await;
        assert!(a.sas.is_none());

        // Refused endpoint dial must fail cleanly and leave next cycle unblocked.
        a.on_sheet_changed(Sheet::Connect).await;
        a.discovered = vec![crate::runtime::discovery::DiscoveredPeer {
            ephemeral_id: [round + 1; 16], addr: closed, channel: Channel::Wifi, last_seen: Instant::now(),
        }];
        a.on_command(Command::PairWith { nearby_id: [round + 1; 16] }).await;
        a.on_sas_prompt(tokio::time::timeout(Duration::from_secs(3), rx.sas.recv()).await.unwrap().unwrap());
        assert_eq!(a.sas.as_ref().map(|s| s.phase), Some(3), "round {round} refused");
        a.on_sheet_changed(Sheet::None).await;
    }

    // Outbound 15-min REST clears on explicit nudge (Connect/Send) or authenticated pairing.
    let (mut lanes, now) = (Lanes::default(), Instant::now());
    let key = [0x42; 32];
    let seen = [(closed, Channel::Wifi)];
    let peers = [Peer { key, lanes: vec![] }];
    let mut t = now;
    for _ in 0..3 {
        let j = lanes.next(&seen, &HashMap::new(), &peers, true, t)[0];
        lanes.done(j, Who::Guess, Outcome::Refused, 128, t);
        t += Duration::from_secs(15);
    }
    assert!(lanes.next(&seen, &HashMap::new(), &peers, true, t).is_empty(), "resting");
    lanes.nudge();
    assert_eq!(lanes.next(&seen, &HashMap::new(), &peers, true, t).len(), 1, "nudge allows immediate retry");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn listener_recovers_with_fresh_port_when_saved_port_is_taken() {
    let (mut a, _rx, dir) = actor("rebind", &[]);
    let lo = LocalInterface { ip: "127.0.0.1".parse().unwrap(), prefix: 8, channel: Channel::Wifi, name: "lo".into() };
    a.sync_interfaces(Some(vec![lo.clone()]));
    let old_port = a.tcp_port;
    assert_ne!(old_port, 0);
    a.sync_interfaces(Some(Vec::new()));
    tokio::time::sleep(Duration::from_millis(80)).await;
    let _squatter = listen(SocketAddr::new(lo.ip, old_port)).unwrap();
    a.sync_interfaces(Some(vec![lo]));
    assert_eq!(a.net.listening().len(), 1);
    assert_ne!(a.tcp_port, old_port, "must rebind a fresh port when old port is busy");
    let _ = std::fs::remove_dir_all(dir);
}
