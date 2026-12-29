//! Bonded transfers over real loopback TCP, with a link lost mid-stream.

mod common;

use common::*;
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event};
use lintel_proto::TransportChannel::{BluetoothRfcomm, Usb, WifiLan};

const BIG: u64 = 16 * MIB;

fn complete(e: &Event) -> bool {
    matches!(
        e,
        Event::TransferComplete { .. } | Event::TransferFailed { .. }
    )
}

fn receiving(inbox: std::path::PathBuf) -> Config {
    Config {
        auto_accept: Some(Conflict::KeepBoth),
        ..Config::new(inbox)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_links_fail_over_to_one() {
    let dir = scratch("failover");
    let src = source_tree(&dir, BIG);
    let (pc, phone) = (Device::new(), Device::new());
    let (send, mut sent) =
        Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());
    let (recv, mut got) = Engine::start(receiving(dir.join("in")), phone.public(), pc.public());
    std::fs::create_dir_all(dir.join("in")).unwrap();

    let mut ids = Vec::new();
    for (kind, limit) in [(WifiLan, u64::MAX), (Usb, 3 * MIB)] {
        let (a, b, _) = link((&pc, 1), (&phone, 2), kind, limit).await;
        recv.add_link(b).await.unwrap();
        ids.push(send.add_link(a).await.unwrap());
    }
    send.send("t", vec![src]).await.unwrap();

    let events = until(&mut sent, complete).await;
    assert!(matches!(
        events.last(),
        Some(Event::TransferComplete { .. })
    ));
    let lost = events.iter().find_map(|e| match e {
        Event::LinkDown { link, requeued, .. } if *link == ids[1] => Some(*requeued),
        _ => None,
    });
    assert!(
        lost.expect("USB link died") > 0,
        "unacknowledged data moved over"
    );
    let carried = events.iter().any(
        |e| matches!(e, Event::Throughput { link, total, .. } if *link == ids[0] && *total > 0),
    );
    assert!(carried, "the Wi-Fi link carried file data too");
    let verified = events
        .iter()
        .filter(|e| matches!(e, Event::FileVerified { .. }));
    assert_eq!(verified.count(), 3);
    until(&mut got, complete).await;
    assert_received(&dir.join("in"), BIG);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_sender_resumes_from_verified_data() {
    let dir = scratch("resume");
    let src = source_tree(&dir, BIG);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    let (recv, mut got) = Engine::start(receiving(dir.join("in")), phone.public(), pc.public());

    let (first, mut sent) =
        Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());
    let (a, b, _) = link((&pc, 1), (&phone, 9), Usb, 8 * MIB).await;
    recv.add_link(b).await.unwrap();
    first.add_link(a).await.unwrap();
    let id = first.send("t", vec![src.clone()]).await.unwrap();
    until(&mut sent, |e| matches!(e, Event::LinkDown { .. })).await;
    drop(first);

    let (second, mut sent) =
        Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());
    let (a, b, carried) = link((&pc, 3), (&phone, 9), Usb, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    second.add_link(a).await.unwrap();
    second.send_as(id, "t", vec![src]).await.unwrap();
    until(&mut sent, complete).await;
    until(&mut got, complete).await;

    let resent = carried.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        resent < BIG - 5 * MIB,
        "verified leaves were sent again: {resent}"
    );
    assert_received(&dir.join("in"), BIG);
}

/// One link of `kind`, both engines, and the whole of `src`.
async fn transfer(
    dir: &std::path::Path,
    kind: lintel_proto::TransportChannel,
    src: &std::path::Path,
) {
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    let (send, mut sent) =
        Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());
    let (recv, mut got) = Engine::start(receiving(dir.join("in")), phone.public(), pc.public());
    let (a, b, _) = link((&pc, 1), (&phone, 2), kind, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();
    send.send("t", vec![src.to_owned()]).await.unwrap();
    let last = until(&mut sent, complete).await;
    assert!(matches!(last.last(), Some(Event::TransferComplete { .. })));
    let last = until(&mut got, complete).await;
    assert!(matches!(last.last(), Some(Event::TransferComplete { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn rfcomm_alone_carries_a_whole_tree() {
    let dir = scratch("rfcomm");
    let src = source_tree(&dir, MIB + 5);
    transfer(&dir, BluetoothRfcomm, &src).await;
    assert_received(&dir.join("in"), MIB + 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn thousands_of_small_files() {
    const FILES: usize = 3_000;
    let dir = scratch("many");
    let src = dir.join("many");
    std::fs::create_dir_all(&src).unwrap();
    for i in 0..FILES {
        std::fs::write(src.join(format!("{i:05}.txt")), i.to_string()).unwrap();
    }
    let started = std::time::Instant::now();
    transfer(&dir, WifiLan, &src).await;
    println!("{FILES} files in {:?}", started.elapsed());
    for i in [0, FILES / 2, FILES - 1] {
        let got = std::fs::read_to_string(dir.join(format!("in/many/{i:05}.txt"))).unwrap();
        assert_eq!(got, i.to_string());
    }
}

/// Keys last an hour, so a long transfer swaps its lanes while it runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_lane_is_swapped_mid_transfer_without_a_pause() {
    let dir = scratch("swap");
    let src = source_tree(&dir, BIG);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config {
        rate_limit: Some(12 * MIB),
        ..Config::new(dir.join("none"))
    };
    let (send, mut sent) = Engine::start(config, pc.public(), phone.public());
    let (recv, mut got) = Engine::start(receiving(dir.join("in")), phone.public(), pc.public());
    let (a, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    let old = send.add_link(a).await.unwrap();
    send.send("t", vec![src]).await.unwrap();
    until(
        &mut sent,
        |e| matches!(e, Event::Progress { done, .. } if *done > BIG / 4),
    )
    .await;

    let (a, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    let new = send.add_link(a).await.unwrap();
    let (mut last, mut gap) = (std::time::Instant::now(), std::time::Duration::ZERO);
    let (mut downs, mut carried) = (Vec::new(), 0);
    until(&mut sent, |e| {
        match e {
            Event::Progress { .. } => {
                gap = gap.max(last.elapsed());
                last = std::time::Instant::now();
            }
            Event::LinkDown { link, .. } => downs.push(*link),
            Event::Throughput { link, total, .. } if *link == new => carried = *total,
            _ => {}
        }
        complete(e)
    })
    .await;
    assert_eq!(downs, [old]);
    assert!(carried > 0, "the new lane took over");
    assert!(gap.as_millis() < 500, "stalled for {gap:?}");
    until(&mut got, complete).await;
    assert_received(&dir.join("in"), BIG);
}
