//! Beacons on every listening IPv4 adapter, following changes to that set.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lintel_core::net::is_local;
use lintel_crypto::Secret;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::runtime::discovery::{
    DISCOVERY_PORT, DiscoveredPeer, PeerTable, decode_beacon, encode_beacon,
};
use crate::runtime::nearby::FAMILY;
use crate::runtime::net_if::LocalInterface;
use crate::runtime::net_watch::Listening;

const BEACON_INTERVAL: Duration = Duration::from_secs(1);
const ID_ROTATE: Duration = Duration::from_secs(600);
/// Snapshots reach the actor at most twice a second.
const PUBLISH_INTERVAL: Duration = Duration::from_millis(500);

/// Directed IPv4 subnet broadcast (`ip | !mask`) so beacons hit the adapter's
/// own subnet route instead of `255.255.255.255` (which VPN tunnels hijack).
pub(crate) fn directed_broadcast(ip: Ipv4Addr, prefix: u8) -> Option<Ipv4Addr> {
    if prefix == 0 || prefix >= 31 {
        return None;
    }
    let mask = !0u32 << (32 - prefix);
    Some(Ipv4Addr::from(u32::from(ip) | !mask))
}

type Datagram = (Ipv4Addr, SocketAddr, Vec<u8>);

struct Beacon {
    ip: Ipv4Addr,
    iface: LocalInterface,
    /// One per adapter, as on Android: the peer dials each address by itself.
    id: [u8; 16],
    socket: Arc<UdpSocket>,
    reader: JoinHandle<()>,
}

impl Drop for Beacon {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

fn bind_udp(ip: Ipv4Addr) -> Option<UdpSocket> {
    let addr = SocketAddrV4::new(ip, DISCOVERY_PORT);
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    let _ = sock.set_broadcast(true);
    let _ = sock.set_reuse_address(true);
    sock.bind(&addr.into()).ok()?;
    sock.set_nonblocking(true).ok()?;
    UdpSocket::from_std(sock.into()).ok()
}

fn open(ip: Ipv4Addr, iface: LocalInterface, family: Family, tx: mpsc::Sender<Datagram>) -> Option<Beacon> {
    let socket = Arc::new(bind_udp(ip)?);
    let rx = socket.clone();
    let reader = tokio::spawn(async move {
        let mut buf = [0u8; 64];
        loop {
            match rx.recv_from(&mut buf).await {
                // A full queue drops the datagram; beacons repeat.
                Ok((n, from)) => {
                    let _ = tx.try_send((ip, from, buf[..n].to_vec()));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    });
    Some(Beacon { ip, iface, id: random_id(family), socket, reader })
}

/// Opens and closes sockets to match `wanted`. A failed bind is retried later.
fn reconcile(beacons: &mut Vec<Beacon>, wanted: &[LocalInterface], family: Family, tx: &mpsc::Sender<Datagram>) {
    let same = |a: &LocalInterface, b: &LocalInterface| {
        (a.ip, a.prefix, a.channel) == (b.ip, b.prefix, b.channel)
    };
    beacons.retain(|b| wanted.iter().any(|w| same(w, &b.iface)));
    for iface in wanted {
        let IpAddr::V4(ip) = iface.ip else { continue };
        if is_local(iface.ip) && !ip.is_loopback() && !beacons.iter().any(|b| b.ip == ip) {
            beacons.extend(open(ip, iface.clone(), family, tx.clone()));
        }
    }
}

/// Runs local discovery on the listening non-VPN IPv4 adapters and emits
/// snapshots of one table.
pub(crate) async fn run_discovery(
    mut net: watch::Receiver<Listening>,
    tx: watch::Sender<Vec<DiscoveredPeer>>,
) {
    let (datagram_tx, mut datagrams) = mpsc::channel(64);
    let mut beacons: Vec<Beacon> = Vec::new();
    let mut rotated_at = Instant::now();
    let mut family = new_family();
    let mut peers = PeerTable::default();
    let mut dirty = false;
    let mut flush = tokio::time::interval(PUBLISH_INTERVAL);
    // With nobody to publish or expire there is no flush, and no burst after.
    flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut interval = tokio::time::interval(BEACON_INTERVAL);

    loop {
        tokio::select! {
            changed = net.changed() => {
                if changed.is_err() {
                    return;
                }
                let wanted = net.borrow_and_update().1.clone();
                reconcile(&mut beacons, &wanted, family, &datagram_tx);
                dirty |= peers.retain_on_link(&wanted);
            }
            _ = interval.tick() => {
                let now = Instant::now();
                let (port, wanted) = net.borrow().clone();
                reconcile(&mut beacons, &wanted, family, &datagram_tx);
                if now.saturating_duration_since(rotated_at) >= ID_ROTATE {
                    family = new_family();
                    beacons.iter_mut().for_each(|b| b.id = random_id(family));
                    rotated_at = now;
                }
                for b in &beacons {
                    let Some(dst) = directed_broadcast(b.ip, b.iface.prefix) else { continue };
                    let pkt = encode_beacon(&b.id, port, b.iface.channel);
                    let _ = b.socket.send_to(&pkt, SocketAddrV4::new(dst, DISCOVERY_PORT)).await;
                }
            }
            _ = flush.tick(), if dirty || !peers.peers().is_empty() => {
                dirty |= peers.expire(Instant::now());
                if std::mem::take(&mut dirty) && tx.send(peers.peers().to_vec()).is_err() {
                    return;
                }
            }
            Some((ip, from, data)) = datagrams.recv() => {
                let Some(b) = beacons.iter().find(|b| b.ip == ip) else { continue };
                if from.ip().is_loopback() || !b.iface.on_link(from.ip()) {
                    continue;
                }
                let Some((id, port, channel)) = decode_beacon(&data) else { continue };
                // Also an earlier id of ours, or a second window on this PC.
                if beacons.iter().any(|own| own.id == id || own.ip == from.ip()) {
                    continue;
                }
                let addr = SocketAddr::new(from.ip(), port);
                dirty |= peers.observe(id, addr, channel, Instant::now());
            }
        }
    }
}

/// The half that this PC's beacons share, so that it shows up once elsewhere.
type Family = [u8; FAMILY];

fn new_family() -> Family {
    Secret::random().map_or([0x42; FAMILY], |s| *s.expose())
}

fn random_id(family: Family) -> [u8; 16] {
    let mut id = Secret::<16>::random().map_or([0x42; 16], |s| *s.expose());
    id[..FAMILY].copy_from_slice(&family);
    id
}
