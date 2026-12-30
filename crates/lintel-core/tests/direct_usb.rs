//! Wi-Fi Direct and USB carry one transfer together, each at its own speed.

mod common;

use std::sync::atomic::Ordering::SeqCst;

use common::*;
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event};
use lintel_proto::TransportChannel::{Usb, WifiDirect};

const BIG: u64 = 48 * MIB;

#[tokio::test(flavor = "multi_thread")]
async fn neither_lane_keeps_the_other_from_working() {
    let dir = scratch("direct-usb");
    let src = source_tree(&dir, BIG);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config { auto_accept: Some(Conflict::KeepBoth), ..Config::new(dir.join("in")) };
    let (send, mut sent) = Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());
    let (recv, _got) = Engine::start(config, phone.public(), pc.public());
    let mut carried = Vec::new();
    for kind in [WifiDirect, Usb] {
        let (a, b, bytes) = link((&pc, 1), (&phone, 2), kind, u64::MAX).await;
        recv.add_link(b).await.unwrap();
        send.add_link(a).await.unwrap();
        carried.push(bytes);
    }
    send.send("t", vec![src]).await.unwrap();
    let over = |e: &Event| matches!(e, Event::TransferComplete { .. } | Event::TransferFailed { .. });
    let events = until(&mut sent, over).await;
    assert!(matches!(events.last(), Some(Event::TransferComplete { .. })));
    assert!(!events.iter().any(|e| matches!(e, Event::LinkDown { .. })), "both stay up");
    let shares: Vec<u64> = carried.iter().map(|c| c.load(SeqCst)).collect();
    assert!(shares.iter().all(|s| *s > BIG / 5), "both work: {shares:?}");
    assert!(shares.iter().sum::<u64>() < BIG * 5 / 4, "and hardly anything twice: {shares:?}");
    assert_received(&dir.join("in"), BIG);
}
