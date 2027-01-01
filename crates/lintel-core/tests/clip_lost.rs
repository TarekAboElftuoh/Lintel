//! A clip is never lost in silence: not with the link that carried it, and not
//! for want of one. It still arrives once only.

mod common;

use std::time::Duration;

use common::*;
use lintel_core::{Config, Engine, Event};
use lintel_proto::TransportChannel::WifiLan;
use tokio::sync::mpsc::Receiver;
use zeroize::Zeroizing;

fn start(name: &str, me: &Device, peer: &Device) -> (Engine, Receiver<Event>) {
    let config = Config { clipboard: true, ..Config::new(scratch(name)) };
    Engine::start(config, me.public(), peer.public())
}

/// The texts that come within a second.
async fn texts(got: &mut Receiver<Event>) -> Vec<String> {
    let mut seen = Vec::new();
    let all = async {
        while let Some(event) = got.recv().await {
            if let Event::Clip { bytes, .. } = event { seen.push(String::from_utf8(bytes.to_vec()).unwrap()); }
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(1), all).await;
    seen
}

async fn say(from: &Engine, text: &str) {
    from.send_clip(1, Zeroizing::new(text.as_bytes().to_vec())).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_copied_without_a_link_goes_with_the_next_one() {
    let (phone, pc) = (Device::new(), Device::new());
    let (from, _events) = start("clip-none", &phone, &pc);
    let (to, mut got) = start("clip-none", &pc, &phone);
    say(&from, "older").await;
    say(&from, "newest").await;
    let (a, b, _) = link((&phone, 1), (&pc, 2), WifiLan, u64::MAX).await;
    to.add_link(b).await.unwrap();
    from.add_link(a).await.unwrap();
    assert_eq!(texts(&mut got).await, ["newest"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_dead_link_swallowed_goes_again_and_arrives_once() {
    let (phone, pc) = (Device::new(), Device::new());
    let (from, _events) = start("clip-dead", &phone, &pc);
    let (to, mut got) = start("clip-dead", &pc, &phone);
    // The PC never reads this one, as after a phone that slept through a change of network.
    let (a, lost, _) = link((&phone, 1), (&pc, 2), WifiLan, u64::MAX).await;
    from.add_link(a).await.unwrap();
    say(&from, "swallowed").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(lost);
    tokio::time::sleep(Duration::from_millis(300)).await;
    for _ in 0..2 {
        let (a, b, _) = link((&phone, 1), (&pc, 2), WifiLan, u64::MAX).await;
        to.add_link(b).await.unwrap();
        from.add_link(a).await.unwrap();
    }
    assert_eq!(texts(&mut got).await, ["swallowed"]);
}
