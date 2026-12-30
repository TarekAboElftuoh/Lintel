//! One link carries files one way and then the other: its speed is the speed of
//! what moves now, not the zero of the way that rests.

mod common;

use common::*;
use lintel_core::storage::Conflict;
use lintel_core::{Config, Direction, Engine, Event};
use lintel_proto::TransportChannel::Usb;

#[tokio::test(flavor = "multi_thread")]
async fn the_way_that_rests_does_not_hide_the_one_that_moves() {
    let dir = scratch("both-ways");
    let (pc, phone) = (Device::new(), Device::new());
    let start = |name: &str, me: [u8; 32], peer: [u8; 32]| {
        let inbox = dir.join(name);
        std::fs::create_dir_all(&inbox).unwrap();
        Engine::start(Config { auto_accept: Some(Conflict::KeepBoth), rate_limit: Some(24_000_000), ..Config::new(inbox) }, me, peer)
    };
    let (here, mut at_here) = start("here", pc.public(), phone.public());
    let (there, mut at_there) = start("there", phone.public(), pc.public());
    let (a, b, _) = link((&pc, 1), (&phone, 2), Usb, u64::MAX).await;
    there.add_link(b).await.unwrap();
    here.add_link(a).await.unwrap();
    let file = dir.join("file.bin");
    std::fs::write(&file, vec![7u8; 24_000_000]).unwrap();

    there.send("t", vec![file.clone()]).await.unwrap();
    until(&mut at_here, |e| matches!(e, Event::TransferComplete { .. })).await;
    until(&mut at_there, |e| matches!(e, Event::TransferComplete { .. })).await;
    // Long enough for the first way to count as resting.
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;

    here.send("t", vec![file]).await.unwrap();
    let seen = until(&mut at_here, |e| matches!(e, Event::TransferComplete { .. })).await;
    let first = seen.iter().position(|e| {
        matches!(e, Event::Throughput { direction: Direction::Send, bytes_per_sec, .. } if *bytes_per_sec > 0)
    });
    let rows = seen[first.expect("the speed of the second way")..].iter();
    let stale = rows.filter(|e| matches!(e, Event::Throughput { direction: Direction::Receive, .. }));
    assert_eq!(stale.count(), 0);
    let _ = std::fs::remove_dir_all(dir);
}
