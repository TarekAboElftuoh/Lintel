//! A transfer that was given up never blocks sending the same folder again.

mod common;

use common::*;
use lintel_core::storage::Conflict;
use lintel_core::{Config, Engine, Event};
use lintel_proto::TransportChannel::Usb;

const BIG: u64 = 12 * MIB;

fn complete(e: &Event) -> bool {
    matches!(
        e,
        Event::TransferComplete { .. } | Event::TransferFailed { .. }
    )
}

async fn run(dir: &str, restart: bool) {
    let dir = scratch(dir);
    let src = source_tree(&dir, BIG);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config {
        auto_accept: Some(Conflict::KeepBoth),
        ..Config::new(dir.join("in"))
    };
    let (recv, _got) = Engine::start(config, phone.public(), pc.public());
    let sender = || Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());

    let (mut send, mut sent) = sender();
    let (a, b, _) = link((&pc, 1), (&phone, 9), Usb, 4 * MIB).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();
    let old = send.send("t", vec![src.clone()]).await.unwrap();
    until(&mut sent, |e| matches!(e, Event::LinkDown { .. })).await;

    let group = if restart {
        (send, sent) = sender();
        3
    } else {
        // Cancelled while no link is up.
        send.abort(old).await.unwrap();
        until(&mut sent, complete).await;
        1
    };
    let (a, b, _) = link((&pc, group), (&phone, 9), Usb, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();
    let new = send.send("t", vec![src]).await.unwrap();
    let events = until(&mut sent, complete).await;
    assert!(
        matches!(events.last(), Some(Event::TransferComplete { transfer }) if *transfer == new)
    );
    assert!(std::fs::read(dir.join("in/payload/big.bin")).unwrap() == pattern(BIG));
}

/// One app goes away in the middle and comes back. Nobody sends anything new:
/// the end that stayed must still notice that this transfer is over.
async fn comes_back_empty_handed(dir: &str, sender_left: bool) {
    let dir = scratch(dir);
    let src = source_tree(&dir, BIG);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    let config = || Config { auto_accept: Some(Conflict::KeepBoth), ..Config::new(dir.join("in")) };
    let start_phone = || Engine::start(config(), phone.public(), pc.public());
    let start_pc = || Engine::start(Config::new(dir.join("none")), pc.public(), phone.public());
    let ((recv, mut got), (send, mut sent)) = (start_phone(), start_pc());
    let (a, b, _) = link((&pc, 1), (&phone, 9), Usb, 4 * MIB).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();
    send.send("t", vec![src]).await.unwrap();
    until(&mut sent, |e| matches!(e, Event::LinkDown { .. })).await;

    if sender_left {
        drop((send, sent));
        let (send, _sent) = start_pc();
        let (a, b, _) = link((&pc, 3), (&phone, 9), Usb, u64::MAX).await;
        recv.add_link(b).await.unwrap();
        send.add_link(a).await.unwrap();
        let seen = until(&mut got, complete).await;
        assert!(matches!(seen.last(), Some(Event::TransferFailed { code: 14, .. })));
    } else {
        drop((recv, got));
        let (recv, _got) = start_phone();
        let (a, b, _) = link((&pc, 1), (&phone, 8), Usb, u64::MAX).await;
        recv.add_link(b).await.unwrap();
        send.add_link(a).await.unwrap();
        until(&mut sent, complete).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sender_comes_back_without_it() {
    comes_back_empty_handed("sender-back", true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_receiver_comes_back_without_it() {
    comes_back_empty_handed("receiver-back", false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_the_sender_restarts() {
    run("orphan", true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_cancel_with_no_link() {
    run("cancel", false).await;
}
