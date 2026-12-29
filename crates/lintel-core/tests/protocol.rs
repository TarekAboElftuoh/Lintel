//! A hostile or broken peer is disconnected; clipboard rules hold.

mod common;

use std::time::Instant;

use common::*;
use lintel_core::session::new_transfer_id;
use lintel_core::storage::Conflict;
use lintel_core::transport::{read_record, write_record};
use lintel_core::wire::{Body, Message, WireEntry};
use lintel_core::{Config, Engine, Event, SecureLink};
use lintel_proto::TransportChannel::{Usb, WifiLan};

/// A raw peer connected to a running engine.
async fn raw(
    dir: &str,
    clipboard: bool,
) -> (SecureLink, Engine, tokio::sync::mpsc::Receiver<Event>, u32) {
    let (pc, phone) = (Device::new(), Device::new());
    let config = Config {
        auto_accept: Some(Conflict::KeepBoth),
        clipboard,
        ..Config::new(scratch(dir))
    };
    let (engine, events) = Engine::start(config, phone.public(), pc.public());
    let (a, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    engine.add_link(b).await.unwrap();
    let id = new_transfer_id(&pc.public(), &phone.public()).unwrap();
    (a, engine, events, id)
}

/// Frames from the engine until it hangs up.
async fn drain(link: &mut SecureLink) -> Vec<Message> {
    let mut seen = Vec::new();
    while let Ok(Ok(messages)) =
        tokio::time::timeout(std::time::Duration::from_secs(10), link.reader.recv()).await
    {
        seen.extend(messages);
    }
    seen
}

fn error_code(messages: &[Message], code: u16) -> bool {
    messages.iter().any(|m| m.body == Body::Error { code })
}

fn down(e: &Event) -> bool {
    matches!(e, Event::LinkDown { .. })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replayed_record_closes_the_channel() {
    let (mut peer, _engine, mut events, _) = raw("replay", false).await;
    let mut plain = Vec::new();
    Message::bare(Body::Ping([1; 8]))
        .encode(WifiLan, &mut plain)
        .unwrap();
    let record = peer.writer.channel.seal(&plain, Instant::now()).unwrap();
    for _ in 0..2 {
        write_record(&mut peer.writer.io, &record).await.unwrap();
    }
    until(&mut events, down).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manifest_gap_is_a_violation() {
    let (mut peer, _engine, mut events, id) = raw("gap", false).await;
    let offer = Body::Offer {
        entries: 1,
        bytes: 1,
        title: "t".into(),
    };
    peer.writer
        .send(&Message::new(id, 0, 0, offer))
        .await
        .unwrap();
    let entry = WireEntry {
        path: "a".into(),
        file: Some((1, 0)),
    };
    let manifest = Body::Manifest(vec![entry]);
    peer.writer
        .send(&Message::new(id, 5, 0, manifest))
        .await
        .unwrap();
    assert!(error_code(&drain(&mut peer).await, 12));
    until(&mut events, down).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn shrinking_credit_is_a_violation() {
    let (mut peer, _engine, mut events, _) = raw("credit", false).await;
    for granted in [100, 99] {
        let credit = Message::bare(Body::Credit { granted });
        peer.writer.send(&credit).await.unwrap();
    }
    assert!(error_code(&drain(&mut peer).await, 12));
    until(&mut events, down).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn clipboard_is_delivered_or_refused() {
    for enabled in [true, false] {
        let (mut peer, _engine, mut events, _) = raw("clip", enabled).await;
        let clip = Body::Clip {
            total: 2,
            kind: 1,
            bytes: zeroize::Zeroizing::new(b"hi".to_vec()),
        };
        peer.writer
            .send(&Message::new(1, 0, 0, clip))
            .await
            .unwrap();
        if enabled {
            let seen = until(&mut events, |e| matches!(e, Event::Clip { .. })).await;
            assert!(
                seen.iter()
                    .any(|e| matches!(e, Event::Clip { bytes, .. } if bytes[..] == *b"hi"))
            );
            continue;
        }
        // Skip the initial CREDIT.
        let refused = async {
            loop {
                if error_code(&peer.reader.recv().await.unwrap(), 11) {
                    break;
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), refused)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn pre_hello_records_are_capped_before_allocation() {
    let mut wire: &[u8] = &[0x10, 0x01, 0, 0];
    assert!(read_record(&mut wire, 4096).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tampered_record_closes_without_an_answer() {
    let (mut peer, _engine, mut events, _) = raw("tamper", false).await;
    let mut plain = Vec::new();
    Message::bare(Body::Ping([1; 8]))
        .encode(WifiLan, &mut plain)
        .unwrap();
    let mut record = peer.writer.channel.seal(&plain, Instant::now()).unwrap();
    record.ciphertext[0] ^= 1;
    write_record(&mut peer.writer.io, &record).await.unwrap();
    let seen = drain(&mut peer).await;
    assert!(!seen.iter().any(|m| matches!(m.body, Body::Error { .. })));
    until(&mut events, down).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_group_tears_down_the_old_links() {
    let (pc, phone) = (Device::new(), Device::new());
    let (engine, mut events) =
        Engine::start(Config::new(scratch("group")), phone.public(), pc.public());
    let (_old, b, _) = link((&pc, 1), (&phone, 2), WifiLan, u64::MAX).await;
    let first = engine.add_link(b).await.unwrap();
    let (_new, b, _) = link((&pc, 7), (&phone, 2), Usb, u64::MAX).await;
    engine.add_link(b).await.unwrap();
    until(
        &mut events,
        |e| matches!(e, Event::LinkDown { link, .. } if *link == first),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_record_length_closes_without_an_answer() {
    use tokio::io::AsyncWriteExt;
    let (mut peer, _engine, mut events, _) = raw("length", false).await;
    peer.writer.io.write_all(&[0, 1, 0]).await.unwrap();
    let seen = drain(&mut peer).await;
    assert!(!seen.iter().any(|m| matches!(m.body, Body::Error { .. })));
    until(&mut events, down).await;
}
