//! Links that go silent and come back, or do not, under the real engine.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

use common::*;
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event};
use lintel_proto::TransportChannel::{self, BluetoothRfcomm, Usb, WifiLan};
use tokio::sync::mpsc::Receiver;

struct Pair {
    send: Engine,
    recv: Engine,
    sent: Receiver<Event>,
    got: Receiver<Event>,
    keys: (Device, Device),
}

impl Pair {
    fn new(dir: &Path, rate_limit: Option<u64>) -> Self {
        std::fs::create_dir_all(dir.join("in")).unwrap();
        let keys = (Device::new(), Device::new());
        let (pc, phone) = (keys.0.public(), keys.1.public());
        let out = Config {
            rate_limit,
            ..Config::new(dir.join("none"))
        };
        let inbox = Config {
            auto_accept: Some(Conflict::KeepBoth),
            ..Config::new(dir.join("in"))
        };
        let (send, sent) = Engine::start(out, pc, phone);
        let (recv, got) = Engine::start(inbox, phone, pc);
        Self {
            send,
            recv,
            sent,
            got,
            keys,
        }
    }

    async fn join(&self, kind: TransportChannel) -> Arc<AtomicBool> {
        let frozen = Arc::new(AtomicBool::new(false));
        let ends = ((&self.keys.0, 1), (&self.keys.1, 2));
        let (a, b, _) = link_with(ends.0, ends.1, kind, u64::MAX, Arc::clone(&frozen)).await;
        self.recv.add_link(b).await.unwrap();
        self.send.add_link(a).await.unwrap();
        frozen
    }
}

fn down(e: &Event) -> bool {
    matches!(e, Event::LinkDown { .. })
}

fn complete(e: &Event) -> bool {
    assert!(!matches!(e, Event::TransferFailed { .. }), "failed");
    matches!(e, Event::TransferComplete { .. })
}

fn past(bytes: u64) -> impl FnMut(&Event) -> bool {
    move |e| matches!(e, Event::Progress { done, .. } if *done > bytes)
}

/// M0 saw Wi-Fi stall for up to a second and lose its link each time.
#[tokio::test(flavor = "multi_thread")]
async fn wifi_alone_survives_a_two_second_stall() {
    const BIG: u64 = 12 * MIB;
    let dir = scratch("stall");
    let src = source_tree(&dir, BIG);
    let mut pair = Pair::new(&dir, Some(8 * MIB));
    let wifi = pair.join(WifiLan).await;
    pair.send.send("t", vec![src]).await.unwrap();
    let mut seen = until(&mut pair.sent, past(BIG / 4)).await;
    wifi.store(true, SeqCst);
    tokio::time::sleep(Duration::from_secs(2)).await;
    wifi.store(false, SeqCst);
    seen.extend(until(&mut pair.sent, complete).await);
    seen.extend(until(&mut pair.got, complete).await);
    assert!(!seen.iter().any(down), "neither side closed it");
    assert_received(&dir.join("in"), BIG);
}

/// The strict 450 ms is checked on the simulator's clock; this only shows that
/// the engine does not wait for the link to be closed.
#[tokio::test(flavor = "multi_thread")]
async fn bluetooth_takes_over_before_wifi_is_closed() {
    const BIG: u64 = 12 * MIB;
    let dir = scratch("takeover");
    let src = source_tree(&dir, BIG);
    let mut pair = Pair::new(&dir, Some(4 * MIB));
    let wifi = pair.join(WifiLan).await;
    pair.join(BluetoothRfcomm).await;
    pair.send.send("t", vec![src]).await.unwrap();
    until(&mut pair.sent, past(BIG / 4)).await;
    wifi.store(true, SeqCst);
    let (mut last, mut gap) = (Instant::now(), Duration::ZERO);
    let seen = until(&mut pair.sent, |e| {
        if matches!(e, Event::Progress { .. }) {
            gap = gap.max(last.elapsed());
            last = Instant::now();
        }
        complete(e)
    })
    .await;
    println!("longest gap {gap:?}");
    assert!(gap < Duration::from_millis(900), "{gap:?}");
    assert!(!seen.iter().any(down));
    until(&mut pair.got, complete).await;
    assert_received(&dir.join("in"), BIG);
}

/// With both links silent, control has nowhere to go until one of them returns.
#[tokio::test(flavor = "multi_thread")]
async fn control_moves_to_the_first_link_that_returns() {
    let dir = scratch("returns");
    let file = dir.join("one.txt");
    std::fs::write(&file, "one").unwrap();
    let mut pair = Pair::new(&dir, None);
    let wifi = pair.join(WifiLan).await;
    let usb = pair.join(Usb).await;
    wifi.store(true, SeqCst);
    usb.store(true, SeqCst);
    tokio::time::sleep(Duration::from_millis(1_000)).await;
    // Both count as silent; the offer takes Wi-Fi, the older of the two.
    pair.send.send("t", vec![file]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    usb.store(false, SeqCst);
    let start = Instant::now();
    let seen = until(&mut pair.sent, complete).await;
    println!("done {:?} after USB returned", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(!seen.iter().any(down));
}

/// Manifests, digests and answers stuck on a silent link go over another one,
/// and what the link still delivers after the end does no harm.
#[tokio::test(flavor = "multi_thread")]
async fn control_leaves_a_silent_link_and_late_frames_are_harmless() {
    const FILES: usize = 600;
    let dir = scratch("control");
    let src = dir.join("many");
    std::fs::create_dir_all(&src).unwrap();
    for i in 0..FILES {
        std::fs::write(src.join(format!("{i:04}.txt")), i.to_string()).unwrap();
    }
    let mut pair = Pair::new(&dir, None);
    let wifi = pair.join(WifiLan).await;
    pair.join(BluetoothRfcomm).await;
    pair.send.send("t", vec![src.clone()]).await.unwrap();
    let mut verified = 0;
    let mut seen = until(&mut pair.sent, |e| {
        verified += usize::from(matches!(e, Event::FileVerified { .. }));
        verified > FILES / 10
    })
    .await;
    let start = Instant::now();
    wifi.store(true, SeqCst);
    seen.extend(until(&mut pair.sent, complete).await);
    let took = start.elapsed();
    println!("the rest took {took:?}");
    assert!(took < Duration::from_millis(4_500), "{took:?}");
    seen.extend(until(&mut pair.got, complete).await);

    wifi.store(false, SeqCst);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let again = dir.join("again.txt");
    std::fs::write(&again, "again").unwrap();
    pair.send.send("t", vec![again]).await.unwrap();
    seen.extend(until(&mut pair.sent, complete).await);
    seen.extend(until(&mut pair.got, complete).await);
    assert!(!seen.iter().any(down));
    assert!(!seen.iter().any(|e| matches!(e, Event::FileFailed { .. })));
    for i in [0, FILES / 2, FILES - 1] {
        let got = std::fs::read_to_string(dir.join(format!("in/many/{i:04}.txt"))).unwrap();
        assert_eq!(got, i.to_string());
    }
    assert!(dir.join("in/again.txt").is_file());
}
