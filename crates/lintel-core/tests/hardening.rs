//! Regressions from the core audit: frame roles, duplicate dials and the
//! telemetry the UI needs.

mod common;

use std::time::Duration;

use common::*;
use lintel_core::session::new_transfer_id;
use lintel_core::storage::Conflict;
use lintel_core::wire::{Body, Message, WireEntry};
use lintel_core::{Config, CoreError, Direction, Engine, Event, SecureLink};
use lintel_proto::TransportChannel::{Usb, WifiLan};

fn offer(bytes: u64) -> Body {
    Body::Offer {
        entries: 1,
        bytes,
        title: "t".into(),
    }
}

/// True if the engine answers `msg` with `ERROR(12)`.
async fn refused(peer: &mut SecureLink, msg: Message) -> bool {
    peer.writer.send(&msg).await.unwrap();
    let violation = Body::Error { code: 12 };
    let wait = async {
        while let Ok(messages) = peer.reader.recv().await {
            if messages.iter().any(|m| m.body == violation) {
                return true;
            }
        }
        false
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn offerer_frames_cannot_claim_our_ids_or_none() {
    let (pc, phone) = (Device::new(), Device::new());
    // An id of the engine's own, which only its receiver-side frames may use.
    let ours = new_transfer_id(&phone.public(), &pc.public()).unwrap();
    let range = || Body::Range(vec![0; 1024]);
    let hostile = [
        (ours, range()),
        (ours, offer(1)),
        (0, offer(1)),
        (0, range()),
    ];
    for (n, (id, body)) in hostile.into_iter().enumerate() {
        let config = Config::new(scratch("roles"));
        let (engine, _events) = Engine::start(config, phone.public(), pc.public());
        let (mut peer, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
        engine.add_link(b).await.unwrap();
        let msg = Message::new(id, 0, 0, body);
        assert!(refused(&mut peer, msg).await, "case {n}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_simultaneous_dial_keeps_one_link() {
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config::new(scratch("dial"));
    let (engine, _events) = Engine::start(config, phone.public(), pc.public());
    let (_a, dialed_by_pc, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    let (dialed_by_phone, _b, _) = link((&phone, 2), (&pc, 1), WifiLan, u64::MAX).await;
    let (winner, loser) = if phone.public() < pc.public() {
        (dialed_by_phone, dialed_by_pc)
    } else {
        (dialed_by_pc, dialed_by_phone)
    };
    engine.add_link(winner).await.unwrap();
    assert!(matches!(
        engine.add_link(loser).await,
        Err(CoreError::Duplicate)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_offer_size_comes_from_the_manifest() {
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config {
        auto_accept: Some(Conflict::KeepBoth),
        ..Config::new(scratch("unknown-size"))
    };
    let (engine, mut events) = Engine::start(config, phone.public(), pc.public());
    let (mut peer, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    engine.add_link(b).await.unwrap();
    let id = new_transfer_id(&pc.public(), &phone.public()).unwrap();
    let entry = WireEntry {
        path: "a.txt".into(),
        file: Some((3, 0)),
    };
    for body in [
        offer(0),
        Body::Manifest(vec![entry]),
        Body::Range(b"abc".to_vec()),
    ] {
        peer.writer
            .send(&Message::new(id, 0, 0, body))
            .await
            .unwrap();
    }
    let seen = until(&mut events, |e| matches!(e, Event::Progress { .. })).await;
    assert!(seen.iter().any(|e| matches!(e, Event::Accepted { .. })));
    assert!(matches!(
        seen.last(),
        Some(Event::Progress {
            done: 3,
            total: 3,
            ..
        })
    ));
}

fn complete(e: &Event) -> bool {
    matches!(
        e,
        Event::TransferComplete { .. } | Event::TransferFailed { .. }
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_skip_and_throughput_reach_the_ui() {
    const BIG: u64 = 8 * MIB;
    let dir = scratch("telemetry");
    let src = source_tree(&dir, BIG);
    let inbox = dir.join("in");
    std::fs::create_dir_all(inbox.join("payload/sub")).unwrap();
    std::fs::write(inbox.join("payload/sub/small.txt"), b"mine").unwrap();
    let (pc, phone) = (Device::new(), Device::new());
    // Slow enough that several reports fall inside the transfer.
    let config = Config {
        rate_limit: Some(8 * MIB),
        ..Config::new(dir.join("none"))
    };
    let (send, mut sent) = Engine::start(config, pc.public(), phone.public());
    let config = Config {
        auto_accept: Some(Conflict::Skip),
        ..Config::new(inbox.clone())
    };
    let (recv, mut got) = Engine::start(config, phone.public(), pc.public());
    let (a, b, _) = link((&pc, 1), (&phone, 2), Usb, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();
    let id = send.send("t", vec![src]).await.unwrap();
    send.pause(id).await.unwrap();
    until(&mut sent, |e| matches!(e, Event::Accepted { .. })).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    while let Ok(event) = sent.try_recv() {
        if let Event::Progress { done, .. } = event {
            assert!(done < BIG, "a paused file moved");
        }
    }
    send.resume(id).await.unwrap();

    let skipped = |e: &Event| matches!(e, Event::FileFailed { path, code: 10, .. } if path == "payload/sub/small.txt");
    let seen = until(&mut sent, complete).await;
    assert!(seen.iter().any(|e| matches!(
        e,
        Event::Throughput { direction: Direction::Send, total, .. } if *total > 0
    )));
    assert!(seen.iter().any(|e| matches!(
        e,
        Event::Progress { done, total, .. } if done == total
    )));
    let theirs = until(&mut got, complete).await;
    assert!(theirs.iter().any(skipped));
    assert!(theirs.iter().any(|e| matches!(
        e,
        Event::Throughput {
            direction: Direction::Receive,
            ..
        }
    )));
    let kept = std::fs::read(inbox.join("payload/sub/small.txt")).unwrap();
    assert_eq!(kept, b"mine");
}

/// Every loose file is a lease of its own, so matching them must stay cheap.
#[tokio::test(flavor = "multi_thread")]
async fn thousands_of_loose_files() {
    const FILES: usize = 3_000;
    let dir = scratch("loose");
    let inbox = dir.join("in");
    std::fs::create_dir_all(&inbox).unwrap();
    let roots: Vec<_> = (0..FILES)
        .map(|i| {
            let path = dir.join(format!("{i:05}.txt"));
            std::fs::write(&path, i.to_string()).unwrap();
            path
        })
        .collect();
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config::new(dir.join("none"));
    let (send, mut sent) = Engine::start(config, pc.public(), phone.public());
    let config = Config {
        auto_accept: Some(Conflict::KeepBoth),
        ..Config::new(inbox.clone())
    };
    let (recv, _got) = Engine::start(config, phone.public(), pc.public());
    let (a, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    recv.add_link(b).await.unwrap();
    send.add_link(a).await.unwrap();
    let started = std::time::Instant::now();
    send.send("t", roots).await.unwrap();
    let seen = until(&mut sent, complete).await;
    println!("{FILES} loose files in {:?}", started.elapsed());
    assert!(matches!(seen.last(), Some(Event::TransferComplete { .. })));
    assert!(inbox.join("02999.txt").is_file());
}
