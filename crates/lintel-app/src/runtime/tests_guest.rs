//! A browser is let in by the compared number, stays a guest, and leaves nothing behind.

use std::time::Duration;

use lintel_core::{Config, Engine, Event};
use lintel_crypto::handshake::SAS_TTL;
use lintel_proto::TransportChannel;
use lintel_webrtc::WebRtcPeer;
use tokio::time::timeout;

use crate::Sheet;
use crate::port::{Channel, Command, DeviceId, State};
use crate::runtime::actor::{Inbound, RuntimeActor};
use crate::runtime::net_if::LocalInterface;
use crate::runtime::pairing::LinkOrigin;
use crate::runtime::room_ws::RoomEvent;
use crate::runtime::sas::{SasPrompt, dial_sas};
use crate::runtime::tests_routing::{A, actor, temp};

type Page = (Engine, tokio::sync::mpsc::Receiver<Event>, [u8; 32]);

/// What the page does: offers, dials, compares. The test plays the room server.
async fn let_in(a: &mut RuntimeActor, rx: &mut Inbound, tag: &str) -> Page {
    use crate::runtime::pairing::PairingContext;
    let other = actor(&format!("{tag}-page"), &[]).0;
    let ctx: std::sync::Arc<PairingContext> = other.ctx.clone();
    ctx.mode.lock().unwrap().open(std::time::Instant::now()).unwrap();

    let mut peer = WebRtcPeer::bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let (offer, pending) = peer.create_offer().unwrap();
    a.on_sheet_changed(Sheet::Portal).await;
    let (reply_tx, reply) = std::sync::mpsc::channel();
    a.room_for_test(reply_tx);
    a.on_room(a.room_seq, RoomEvent::Offer { from: "ab12".into(), epoch: 1, sdp: offer.to_sdp_string() });
    let answer = tokio::task::spawn_blocking(move || reply.recv_timeout(Duration::from_secs(10)).unwrap()).await.unwrap();
    let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!((answer["to"].as_str(), answer["epoch"].as_u64()), (Some("ab12"), Some(1)));
    assert!(!answer.to_string().contains(&a.ctx.identity().name), "the server learns no name");
    let answer = str0m_answer(answer["sdp"]["sdp"].as_str().unwrap());
    peer.accept_answer(pending, answer).unwrap();
    let (stream, ready) = peer.spawn();
    ready.await.unwrap().unwrap();

    let (tx, mut prompts) = tokio::sync::mpsc::unbounded_channel();
    let keys = ctx.keys.clone();
    let page = tokio::spawn(dial_sas(async move { Ok(stream) }, TransportChannel::WebRtc, ctx, tx));
    let Some(SasPrompt::Show { code, answer_tx, .. }) = prompts.recv().await else { panic!("no number") };
    let prompt = timeout(SAS_TTL, rx.sas.recv()).await.unwrap().unwrap();
    a.on_sas_prompt(prompt);
    let shown = a.sas.as_ref().unwrap();
    assert!(shown.guest && shown.code == code && shown.peer.is_none());
    assert_eq!(a.active_sheet, Sheet::Sas);
    assert!(a.guests.is_empty(), "nobody is let in before both match");
    answer_tx.send(true).await.unwrap();
    let id = a.sas.as_ref().unwrap().id;
    a.on_command(Command::SasAnswer { attempt_id: id, matched: true }).await;
    let (link, _) = page.await.unwrap().unwrap();
    let (link2, origin, ip) = timeout(SAS_TTL, rx.link.recv()).await.unwrap().unwrap();
    assert!(matches!(origin, LinkOrigin::Guest(_)) && ip.is_none());
    a.on_link_from(link2, origin, ip).await;

    let (engine, events) = Engine::start(Config::new(temp(&format!("{tag}-in"))), *keys.public(), link.peer_static);
    engine.add_link(link).await.unwrap();
    (engine, events, *keys.public())
}

fn str0m_answer(sdp: &str) -> str0m::change::SdpAnswer { str0m::change::SdpAnswer::from_sdp_string(sdp).unwrap() }

fn ready(tag: &str, peers: &[[u8; 32]]) -> (RuntimeActor, Inbound, std::path::PathBuf) {
    let (mut a, rx, dir) = actor(tag, peers);
    a.ifaces = vec![LocalInterface { ip: "127.0.0.1".parse().unwrap(), prefix: 8, channel: Channel::Wifi, name: "test".into() }];
    (a, rx, dir)
}

/// Feeds the actor until `done`.
async fn until(a: &mut RuntimeActor, rx: &mut Inbound, done: impl Fn(&RuntimeActor) -> bool) {
    timeout(Duration::from_secs(15), async {
        while !done(a) { let (key, ev) = rx.core.recv().await.unwrap(); a.on_core_event(key, ev); }
    }).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_sends_receives_and_is_forgotten() {
    let (mut a, mut rx, dir) = ready("guest", &[A]);
    a.change_prefs(|p| (p.trusted, p.clipboard) = (true, true));
    let (page, mut heard, key) = let_in(&mut a, &mut rx, "guest").await;
    until(&mut a, &mut rx, |a| a.peers.get(&key).is_some_and(|p| !p.routes.is_empty())).await;

    // Known while it is here, and nowhere on disk.
    assert!(a.is_guest(&key) && !a.is_paired(&key) && a.store.peers().len() == 1);
    a.publish();
    let live = a.model.live.clone().unwrap();
    let id = DeviceId::Paired(key).encode();
    assert!(live.devices.iter().any(|d| d.id == id && d.guest && d.paired) && live.trusted.iter().any(|(t, _)| *t == id));
    assert!(live.browser && live.room.is_none(), "the server is left once both matched");

    // With the shared clipboard on it stays, and gets nothing of it.
    a.selected = Some(DeviceId::Paired(key));
    assert!(!a.sync_consent() && a.peers.contains_key(&key));
    assert_eq!(a.clip_peer(), None);
    a.selected = None;
    assert_eq!(a.clip_peer(), None, "not as the only one connected either");

    // "From paired devices without asking" is not for guests.
    let file = dir.join("from-page.txt");
    std::fs::write(&file, b"hello").unwrap();
    page.send("from-page.txt", vec![file.clone()]).await.unwrap();
    until(&mut a, &mut rx, |a| !a.offers.is_empty()).await;
    let transfer = a.offers[0].transfer;
    a.on_command(Command::Accept { peer_key: key, transfer_id: transfer, conflict: 0 }).await;
    until(&mut a, &mut rx, |a| a.model.state == State::Done).await;
    assert_eq!(std::fs::read(a.inbox.join("from-page.txt")).unwrap(), b"hello");

    // The other way, and the page goes away in the middle of it.
    let big = dir.join("big.bin");
    std::fs::write(&big, vec![7u8; 3_000_000]).unwrap();
    a.on_command(Command::AddFiles(vec![big])).await;
    a.on_command(Command::Send { peer_key: key }).await;
    timeout(Duration::from_secs(10), async { while !matches!(heard.recv().await, Some(Event::Offered { .. })) {} }).await.unwrap();
    // While the page is silent the window says that it waits, and goes on when bytes move.
    let t = std::time::Instant::now();
    (a.model.state, a.model.done) = (State::Active, 5);
    assert!(!a.watch_guest(t) && !a.watch_guest(t + Duration::from_secs(5)));
    assert!(a.watch_guest(t + Duration::from_secs(7)) && a.model.state == State::Stalled);
    a.model.done = 6;
    assert!(a.watch_guest(t + Duration::from_secs(8)) && a.model.state == State::Active);
    drop((page, heard));
    until(&mut a, &mut rx, |a| a.guests.is_empty()).await;
    assert_eq!(a.model.state, State::Failed);
    assert!(!a.peers.contains_key(&key) && a.store.peers().len() == 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_phone_cannot_take_the_number_on_screen() {
    let (mut a, _rx, dir) = ready("guest-two", &[]);
    a.on_sheet_changed(Sheet::Portal).await;
    let (tx, _reply) = std::sync::mpsc::channel();
    a.room_for_test(tx);
    let offer = |from: &str, epoch| RoomEvent::Offer { from: from.into(), epoch, sdp: "v=0".into() };
    a.on_room(a.room_seq, offer("aa", 5));
    assert!(a.guest_on_its_way());
    a.on_room(a.room_seq, offer("bb", 9));
    assert_eq!(a.attempt_of(), Some(("aa".into(), 5)));
    a.on_room(a.room_seq, offer("aa", 6));
    assert_eq!(a.attempt_of(), Some(("aa".into(), 5)), "not in the same second");
    a.age_attempt();
    a.on_room(a.room_seq, offer("bb", 9));
    a.on_room(a.room_seq, offer("aa", 5));
    assert_eq!(a.attempt_of(), Some(("aa".into(), 5)));
    a.on_room(a.room_seq, offer("aa", 6));
    assert_eq!(a.attempt_of(), Some(("aa".into(), 6)), "the same phone may start over");
    a.on_room(a.room_seq + 1, offer("aa", 7));
    assert_eq!(a.attempt_of(), Some(("aa".into(), 6)), "another room's news");
    // Any other sheet, or none, and the server hears no more.
    a.on_sheet_changed(Sheet::History).await;
    assert!(a.room.is_none() && a.live_room().is_none());
    let _ = std::fs::remove_dir_all(dir);
}
