//! A screenshot crosses whole, but only to a peer that said it takes one.

mod common;

use std::time::Duration;

use common::*;
use lintel_core::{Config, Engine, Event};
use lintel_proto::TransportChannel::{self, BluetoothRfcomm, WifiLan};
use lintel_proto::message::caps;
use zeroize::Zeroizing;

/// Whether a PNG of `len` bytes gets there.
async fn arrives(name: &str, len: usize, peer_caps: u32, kind: TransportChannel) -> bool {
    let (phone, pc) = (Device::new(), Device::new());
    let start = |me: [u8; 32], peer: [u8; 32]| {
        let config = Config { clipboard: true, ..Config::new(scratch(name)) };
        Engine::start(config, me, peer)
    };
    let (from, _sent) = start(phone.public(), pc.public());
    let (to, mut got) = start(pc.public(), phone.public());
    let (mut a, b, _) = link((&phone, 1), (&pc, 2), kind, u64::MAX).await;
    a.peer.caps = peer_caps;
    to.add_link(b).await.unwrap();
    from.add_link(a).await.unwrap();
    let mut png = pattern(len as u64);
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    from.send_clip(2, Zeroizing::new(png.clone())).await.unwrap();
    // Text behind it shows that the link lives on, and that nothing is waiting.
    from.send_clip(1, Zeroizing::new(b"after".to_vec())).await.unwrap();
    let text = |e: &Event| matches!(e, Event::Clip { kind: 1, .. } | Event::LinkDown { .. });
    let wait = tokio::time::timeout(Duration::from_secs(30), until(&mut got, text));
    let seen = wait.await.expect("the text never came");
    assert!(!seen.iter().any(|e| matches!(e, Event::LinkDown { .. })));
    seen.iter().any(|e| matches!(e, Event::Clip { kind: 2, bytes } if bytes[..] == png[..]))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_picture_goes_only_to_a_peer_that_takes_it() {
    let large = 5 << 20;
    assert!(arrives("pic-new", large, caps::PICTURE, WifiLan).await);
    assert!(!arrives("pic-old", large, 0, WifiLan).await);
    assert!(!arrives("pic-radio", large, caps::PICTURE, BluetoothRfcomm).await);
    assert!(arrives("pic-small", 900 << 10, 0, WifiLan).await, "as it always was");
    assert!(!arrives("pic-huge", (16 << 20) + 1, caps::PICTURE, WifiLan).await);
}
