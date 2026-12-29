//! Adapters that appear and disappear after launch. Loopback addresses stand
//! in for adapters; nothing is broadcast and no real adapter is listed.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use lintel_core::Event;
use lintel_core::wire::PeerPath;
use lintel_proto::TransportChannel;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::Sheet;
use crate::port::Channel;
use crate::runtime::discovery::PeerTable;
use crate::runtime::net_if::{LocalInterface, pick_portal_ip};
use crate::runtime::pairing::LinkOrigin;
use crate::runtime::tests_routing::actor;

fn iface(ip: &str, channel: Channel, name: &str) -> LocalInterface {
    LocalInterface { ip: ip.parse().unwrap(), prefix: 8, channel, name: name.into() }
}

fn wifi() -> LocalInterface {
    iface("127.0.0.1", Channel::Wifi, "Wi-Fi")
}

fn tether() -> LocalInterface {
    iface("127.0.0.2", Channel::Usb, "Ethernet 3")
}

async fn connect(ip: &str, port: u16) -> Option<TcpStream> {
    let addr = SocketAddr::new(ip.parse().unwrap(), port);
    timeout(Duration::from_millis(500), TcpStream::connect(addr)).await.ok()?.ok()
}

/// Still open after a short wait.
async fn open(stream: &mut TcpStream) -> bool {
    timeout(Duration::from_millis(200), stream.read(&mut [0u8; 1])).await.is_err()
}

#[tokio::test(flavor = "multi_thread")]
async fn late_adapters_get_a_listener_on_one_port_and_lose_it_when_gone() {
    let (mut a, _rx, dir) = actor("hotplug", &[]);
    a.sync_interfaces(Some(Vec::new()));
    assert_eq!(a.tcp_port, 0, "no adapter at launch");
    a.sync_interfaces(Some(vec![wifi()]));
    let port = a.tcp_port;
    assert!(port != 0 && connect("127.0.0.1", port).await.is_some());
    assert!(connect("127.0.0.2", port).await.is_none());

    a.sync_interfaces(Some(vec![wifi(), tether()]));
    // The dropped probes above count as failures from this source.
    sleep(Duration::from_millis(100)).await;
    *a.ctx.backoff.lock().unwrap() = Default::default();
    let mut pending = connect("127.0.0.2", port).await.expect("same port on the new adapter");
    sleep(Duration::from_millis(100)).await;

    a.sync_interfaces(None);
    assert_eq!(a.net.listening().len(), 2, "a failed scan changes nothing");

    let mut renamed = tether();
    renamed.name = "Phone".into();
    a.sync_interfaces(Some(vec![wifi(), renamed]));
    assert_eq!(a.net.listening()[1].name, "Ethernet 3", "a rename keeps the listener");

    a.sync_interfaces(Some(vec![wifi()]));
    sleep(Duration::from_millis(100)).await;
    assert!(connect("127.0.0.2", port).await.is_none(), "removed adapter stops accepting");
    assert!(open(&mut pending).await, "a handshake under way is left to finish");
    assert!(connect("127.0.0.1", port).await.is_some());

    a.sync_interfaces(Some(Vec::new()));
    a.sync_interfaces(Some(vec![tether()]));
    assert_eq!(a.tcp_port, port, "the port outlives every adapter");
    assert!(connect("127.0.0.2", port).await.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_qr_gains_new_addresses_without_replacing_the_offer() {
    let (mut a, _rx, dir) = actor("hotplug-qr", &[]);
    a.on_sheet_changed(Sheet::Connect).await;
    let expires = a.qr_expires;
    assert!(a.qr_payload.is_none(), "nothing listens yet");
    let ctx = a.ctx.clone();
    let secret = || {
        let mut slot = ctx.qr_offer.lock().unwrap();
        *slot.as_mut().unwrap().psk(Instant::now()).unwrap().expose()
    };
    let before = secret();

    // Loopback is never written into a QR.
    a.sync_interfaces(Some(vec![wifi()]));
    assert!(a.qr_payload.is_none());
    // Needs a real LAN address: only a bound listener is advertised.
    if let Some(ip) = pick_portal_ip() {
        let mut lan = wifi();
        lan.ip = ip;
        a.sync_interfaces(Some(vec![wifi(), lan]));
        if a.net.listening().len() == 2 {
            assert!(a.qr_payload.is_some(), "the open code now carries the address");
        }
    }
    assert_eq!(a.qr_expires, expires);
    assert_eq!(secret(), before, "the scanned secret stays valid");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn peers_of_a_removed_adapter_are_forgotten() {
    let mut table = PeerTable::default();
    let now = Instant::now();
    table.observe([1; 16], "192.168.1.20:9".parse().unwrap(), Channel::Wifi, now);
    table.observe([2; 16], "10.0.0.20:9".parse().unwrap(), Channel::Usb, now);
    let mut lan = iface("192.168.1.10", Channel::Wifi, "Wi-Fi");
    lan.prefix = 24;
    assert!(table.retain_on_link(std::slice::from_ref(&lan)));
    assert_eq!(table.peers().len(), 1);
    assert_eq!(table.peers()[0].ephemeral_id, [1; 16]);
    assert!(!table.retain_on_link(&[lan]));
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_an_interface_drops_its_live_link_immediately() {
    let keys = lintel_crypto::StaticKeypair::generate().unwrap();
    let peer_key = *keys.public();
    let (mut pc, mut rx, dir) = actor("drop-if", &[peer_key]);
    pc.sync_interfaces(Some(vec![wifi(), tether()]));
    let port = pc.tcp_port;

    let mut remote_peers = lintel_crypto::handshake::PairedPeers::default();
    remote_peers.add(*pc.ctx.keys.public());
    let me = lintel_core::connect::Identity {
        group_id: [9; 16],
        caps: lintel_proto::message::caps::PATHS | lintel_proto::message::caps::CADENCE,
        name: "Phone".into(),
    };
    let stream = lintel_core::net::connect(SocketAddr::new("127.0.0.2".parse().unwrap(), port))
        .await
        .unwrap();
    let phone_link = lintel_core::connect::dial_ik(
        Box::new(stream),
        TransportChannel::Usb,
        &keys,
        *pc.ctx.keys.public(),
        &me,
    )
    .await
    .unwrap();
    let (srv_link, origin, local_ip) = timeout(Duration::from_secs(5), rx.link.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(origin, LinkOrigin::Ik);
    assert_eq!(local_ip, Some("127.0.0.2".parse().unwrap()));
    pc.on_link_from(srv_link, origin, local_ip).await;
    // Wait for LinkUp.
    timeout(Duration::from_secs(5), async {
        while let Some((k, ev)) = rx.core.recv().await {
            let up = matches!(ev, Event::LinkUp { channel: TransportChannel::Usb, .. });
            pc.on_core_event(k, ev);
            if up { break; }
        }
    })
    .await
    .unwrap();

    // Remove the USB interface: link must drop immediately (not wait 5 s timeout).
    let start = Instant::now();
    pc.sync_interfaces(Some(vec![wifi()]));
    timeout(Duration::from_millis(800), async {
        while let Some((k, ev)) = rx.core.recv().await {
            let down = matches!(ev, Event::LinkDown { channel: TransportChannel::Usb, .. });
            pc.on_core_event(k, ev);
            if down { break; }
        }
    })
    .await
    .expect("USB link must drop immediately when its adapter leaves");
    assert!(start.elapsed() < Duration::from_millis(800));
    drop(phone_link);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn peer_paths_ignore_off_link_and_public_addresses() {
    let peer_key = [7u8; 32];
    let (mut pc, _rx, dir) = actor("paths-filter", &[peer_key]);
    pc.ifaces = vec![iface("192.168.1.10", Channel::Wifi, "Wi-Fi")];
    pc.ifaces[0].prefix = 24;
    let public = PeerPath {
        channel: TransportChannel::WifiLan, ip: "8.8.8.8".parse().unwrap(), prefix: 24, port: 5000,
    };
    let loopback = PeerPath {
        channel: TransportChannel::WifiLan, ip: "127.0.0.1".parse().unwrap(), prefix: 8, port: 5000,
    };
    let off_link = PeerPath {
        channel: TransportChannel::Usb, ip: "10.0.0.9".parse().unwrap(), prefix: 24, port: 5000,
    };
    pc.on_peer_paths(peer_key, vec![public, loopback, off_link]);
    assert!(!pc.lanes.advertises(&peer_key, public.ip));
    assert!(!pc.lanes.advertises(&peer_key, loopback.ip));
    assert!(pc.lanes.advertises(&peer_key, off_link.ip));
    assert!(pc.peers.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn dial_lanes_preserves_first_peer_ip_attribution() {
    let (peer_a, peer_b) = ([1u8; 32], [2u8; 32]);
    let (mut pc, mut rx, dir) = actor("dial-attr", &[peer_a, peer_b]);
    let mut lan = iface("192.168.1.10", Channel::Wifi, "Wi-Fi");
    lan.prefix = 24;
    pc.ifaces = vec![lan];
    let shared_ip: std::net::IpAddr = "192.168.1.50".parse().unwrap();
    pc.ctx.remember(shared_ip, peer_a);
    pc.ensure_engine(peer_a, Channel::Wifi);
    pc.peers.get_mut(&peer_a).unwrap().routes.push((Channel::Wifi, 1));
    let spoof = PeerPath { channel: TransportChannel::WifiLan, ip: shared_ip, prefix: 24, port: 5000 };
    pc.on_peer_paths(peer_b, vec![spoof]);
    // peer_a already owns shared_ip and has a Wifi lane: peer_b must not overwrite attribution or dial.
    assert!(rx.dialed.try_recv().is_err());
    assert_eq!(pc.ctx.known_ips.lock().unwrap().get(&shared_ip), Some(&peer_a));
    let _ = std::fs::remove_dir_all(dir);
}
