//! Engines that rest between transfers: what they stop doing, and that they
//! still notice a lost link as soon as a transfer starts.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

use common::*;
use lintel_core::connect::{Identity, accept_ik, dial_ik};
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event, net};
use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel::{self, BluetoothRfcomm, WifiLan};
use lintel_proto::message::caps;
use std::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::Receiver;

/// Past the linger and the last reports, so both ends rest.
const REST: Duration = Duration::from_millis(4_500);

/// Loopback both ways; silent, losing nothing, while `frozen` is set.
async fn wire(a: &StaticKeypair, b: &StaticKeypair, kind: TransportChannel, frozen: Arc<AtomicBool>) -> (lintel_core::SecureLink, lintel_core::SecureLink) {
    let server = net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = server.local_addr().unwrap();
    let mut peers = PairedPeers::default();
    peers.add(*a.public());
    let (peers, slots) = (Mutex::new(peers), HandshakeSlots::default());
    let identity = |group| Identity { group_id: [group; 16], caps: caps::CADENCE, name: "t".into() };
    let accept = async {
        let (tcp, _) = net::accept(&server).await.unwrap();
        accept_ik(Box::new(tcp), kind, b, &peers, &slots, &identity(2)).await
    };
    let dial = async {
        let tcp = net::connect(addr).await.unwrap();
        let (near, far) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let (mut fr, mut fw) = tokio::io::split(far);
            let (mut tr, mut tw) = tcp.into_split();
            let (mut up, mut down) = (vec![0; 16 * 1024], vec![0; 16 * 1024]);
            loop {
                while frozen.load(SeqCst) {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                tokio::select! {
                    n = fr.read(&mut up) => match n {
                        Ok(n) if n > 0 && tw.write_all(&up[..n]).await.is_ok() => {}
                        _ => break,
                    },
                    n = tr.read(&mut down) => match n {
                        Ok(n) if n > 0 && fw.write_all(&down[..n]).await.is_ok() => {}
                        _ => break,
                    },
                }
            }
        });
        dial_ik(Box::new(near), kind, a, *b.public(), &identity(1)).await
    };
    let (accepted, dialed) = tokio::join!(accept, dial);
    (dialed.unwrap(), accepted.unwrap())
}

struct Rig {
    send: Engine,
    _recv: Engine,
    sent: Receiver<Event>,
    got: Receiver<Event>,
    wifi: Arc<AtomicBool>,
}

async fn rig(dir: &Path) -> Rig {
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (a, b) = (StaticKeypair::generate().unwrap(), StaticKeypair::generate().unwrap());
    let (send, sent) = Engine::start(Config { rate_limit: Some(8 * MIB), ..Config::new(dir.join("none")) }, *a.public(), *b.public());
    let config = Config { auto_accept: Some(Conflict::KeepBoth), ..Config::new(dir.join("in")) };
    let (recv, got) = Engine::start(config, *b.public(), *a.public());
    let wifi = Arc::new(AtomicBool::new(false));
    for (kind, frozen) in [(WifiLan, Arc::clone(&wifi)), (BluetoothRfcomm, Arc::default())] {
        let (dialed, accepted) = wire(&a, &b, kind, frozen).await;
        recv.add_link(accepted).await.unwrap();
        send.add_link(dialed).await.unwrap();
    }
    Rig { send, _recv: recv, sent, got, wifi }
}

fn drain(events: &mut Receiver<Event>) -> usize {
    std::iter::from_fn(|| events.try_recv().ok()).count()
}

async fn next_progress(events: &mut Receiver<Event>) {
    until(events, |e| matches!(e, Event::Progress { .. })).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resting_engine_reports_nothing_and_keeps_its_links() {
    let dir = scratch("quiet-idle");
    let mut rig = rig(&dir).await;
    tokio::time::sleep(REST).await;
    drain(&mut rig.sent);
    drain(&mut rig.got);
    // Long enough for two quiet keepalives each way.
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert_eq!((drain(&mut rig.sent), drain(&mut rig.got)), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_lost_mid_transfer_after_a_rest_hands_over_fast() {
    let dir = scratch("quiet-mid");
    // At 8 MiB/s it must outlast the 1.5 s watched below, or progress just ends.
    let src = source_tree(&dir, 24 * MIB);
    let mut rig = rig(&dir).await;
    tokio::time::sleep(REST).await;
    rig.send.send("t", vec![src]).await.unwrap();
    until(&mut rig.sent, |e| matches!(e, Event::Progress { done, .. } if *done > 3 * MIB)).await;
    drain(&mut rig.sent);
    rig.wifi.store(true, SeqCst);
    let since = Instant::now();
    // What was already confirmed is read first, then what Bluetooth moves.
    let mut gap = Duration::ZERO;
    let mut last = since;
    while since.elapsed() < Duration::from_millis(1_500) {
        next_progress(&mut rig.sent).await;
        gap = gap.max(last.elapsed());
        last = Instant::now();
    }
    assert!(gap <= Duration::from_millis(450), "{gap:?}");
}

/// The link dies while nobody is looking: its long quiet must not hide it.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_lost_during_a_rest_does_not_stall_the_next_transfer() {
    let dir = scratch("quiet-dead");
    let src = source_tree(&dir, 4 * MIB);
    let mut rig = rig(&dir).await;
    tokio::time::sleep(REST).await;
    rig.wifi.store(true, SeqCst);
    let start = Instant::now();
    rig.send.send("t", vec![src]).await.unwrap();
    next_progress(&mut rig.sent).await;
    // Without a probe this waits out the 10 s that a resting peer is allowed.
    assert!(start.elapsed() <= Duration::from_millis(1_500), "{:?}", start.elapsed());
}

/// Regression: peer sent CADENCE(5000) while local engine is already brisk
/// (e.g., from another channel joining). Starting a send must still probe.
#[tokio::test(flavor = "multi_thread")]
async fn send_probes_slow_cadence_lane_even_when_already_brisk() {
    let dir = scratch("quiet-brisk-probe");
    let src = source_tree(&dir, 4 * MIB);
    let mut rig = rig(&dir).await;
    // Both sides rest and exchange CADENCE(5000).
    tokio::time::sleep(REST).await;
    // Freeze Wi-Fi while its peer_cadence_ns is 5000 ms.
    rig.wifi.store(true, SeqCst);
    // Pause/unpause or clip keeps brisk/command path active, then start send.
    rig.send.send("t1", vec![src.clone()]).await.unwrap();
    let start = Instant::now();
    next_progress(&mut rig.sent).await;
    assert!(start.elapsed() <= Duration::from_millis(1_500), "{:?}", start.elapsed());
}
