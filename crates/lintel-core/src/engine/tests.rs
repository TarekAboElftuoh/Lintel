use std::sync::Mutex;
use std::time::{Duration, Instant};

use lintel_crypto::handshake::PairedPeers;
use lintel_crypto::{HandshakeSlots, StaticKeypair};
use lintel_proto::TransportChannel::WifiLan;
use tokio::sync::mpsc;

use super::Config;
use super::actor::Actor;
use crate::connect::{Identity, accept_ik, dial_ik};
use crate::events::Events;
use crate::wire::{Body, Message};

/// `CREDIT` and `PONG` queued for a dead link must not reach a live one.
#[tokio::test]
async fn link_bound_frames_die_with_their_link() {
    let pc = StaticKeypair::generate().unwrap();
    let phone = StaticKeypair::generate().unwrap();
    let mut paired = PairedPeers::default();
    paired.add(*pc.public());
    let (paired, slots) = (Mutex::new(paired), HandshakeSlots::default());
    let me = |group| Identity {
        group_id: [group; 16],
        caps: 0,
        name: "t".into(),
    };
    let (near, far) = tokio::io::duplex(1 << 16);
    let (ours, theirs) = (me(1), me(2));
    let (dialed, accepted) = tokio::join!(
        dial_ik(Box::new(near), WifiLan, &pc, *phone.public(), &ours),
        accept_ik(Box::new(far), WifiLan, &phone, &paired, &slots, &theirs),
    );
    let mut peer = accepted.unwrap();

    let (events, _seen) = Events::new();
    let config = Config::new(std::env::temp_dir());
    let mut actor = Actor::new(config, *pc.public(), *phone.public(), events);
    let (inbound, _inbound) = mpsc::channel(8);
    let (reply, added) = tokio::sync::oneshot::channel();
    let link = Box::new(dialed.unwrap());
    actor.command(super::Command::AddLink(link, reply), &inbound);
    let live = added.await.unwrap().unwrap();

    let dead = Some(live + 1);
    let marker = Body::Abort { code: 1 };
    actor.out.extend([
        (dead, Message::bare(Body::Credit { granted: 1 << 40 })),
        (dead, Message::bare(Body::Pong([7; 8]))),
        (None, Message::new(5, 0, 0, marker.clone())),
    ]);
    actor.pump();
    let wait = async {
        loop {
            for m in peer.reader.recv().await.unwrap() {
                let stray = matches!(m.body, Body::Credit { granted } if granted == 1 << 40);
                assert!(!stray && !matches!(m.body, Body::Pong(_)), "rerouted");
                if m.body == marker {
                    return;
                }
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .unwrap();
}

#[test]
fn a_repeat_asked_for_too_soon_waits_and_still_goes() {
    let (events, _seen) = Events::new();
    let config = Config::new(std::env::temp_dir());
    let mut actor = Actor::new(config, [1; 32], [2; 32], events);
    actor.epoch = Instant::now() - Duration::from_secs(10);
    actor.aborted.push_back(5);
    actor.resend_soon();
    for _ in 0..50 {
        actor.resend_soon();
    }
    assert_eq!(actor.out.len(), 1, "a flapping link repeats once");
    assert!(actor.resend_due);
    // A lost link does not wait.
    actor.resend();
    assert_eq!(actor.out.len(), 2);
    actor.resend_soon();
    actor.resent_at = Some(0);
    actor.liveness(actor.now());
    assert_eq!(actor.out.len(), 3, "the deferred one goes on a tick");
    assert!(!actor.resend_due);
}
