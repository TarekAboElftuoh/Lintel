//! PC to phone clipboard, end to end: the real actor, real links over loopback,
//! and a core engine standing in for the phone, which outlives the PC's engines.

use std::time::Duration;

use lintel_core::connect::{Identity, dial_ik};
use lintel_core::{Config, Engine, Event};
use lintel_crypto::StaticKeypair;
use lintel_proto::TransportChannel;
use tokio::sync::mpsc::Receiver;
use zeroize::Zeroizing;

use super::tests_routing::actor;
use crate::Sheet;
use crate::port::Command;
use crate::runtime::actor::{Inbound, RuntimeActor};
use crate::runtime::clipboard::{CLIP_PNG, CLIP_TEXT};
use crate::runtime::pairing::{LinkOrigin, accept_connection};

const KIND: TransportChannel = TransportChannel::WifiLan;

struct Phone {
    keys: StaticKeypair,
    me: Identity,
    engine: Engine,
    events: Receiver<Event>,
}

impl Phone {
    fn new(pc: &RuntimeActor, inbox: std::path::PathBuf) -> Self {
        let keys = StaticKeypair::generate().unwrap();
        let mut config = Config::new(inbox);
        config.clipboard = true;
        let (engine, events) = Engine::start(config, *keys.public(), *pc.ctx.keys.public());
        let me = Identity { group_id: [7; 16], caps: 0, name: "CPH2585".into() };
        Self { keys, me, engine, events }
    }

    /// The next clip, or `None` when none comes.
    async fn clip(&mut self) -> Option<String> {
        let next = async {
            loop {
                if let Event::Clip { bytes, .. } = self.events.recv().await? {
                    return Some(String::from_utf8(bytes.to_vec()).unwrap());
                }
            }
        };
        tokio::time::timeout(Duration::from_millis(1500), next).await.ok().flatten()
    }
}

/// Dials the PC as the phone does, and lets the PC hear that the link is up.
async fn relink(pc: &mut RuntimeActor, rx: &mut Inbound, phone: &Phone) {
    relink_as(pc, rx, phone, LinkOrigin::Ik).await;
}

async fn relink_as(pc: &mut RuntimeActor, rx: &mut Inbound, phone: &Phone, origin: LinkOrigin) {
    let server = lintel_core::net::listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = server.local_addr().unwrap();
    let (ctx, sas) = (pc.ctx.clone(), pc.sas_tx.clone());
    let accept = async {
        let (tcp, _) = lintel_core::net::accept(&server).await.unwrap();
        accept_connection(tcp, KIND, ctx, sas).await.unwrap()
    };
    let dial = async {
        let tcp = lintel_core::net::connect(addr).await.unwrap();
        dial_ik(Box::new(tcp), KIND, &phone.keys, *pc.ctx.keys.public(), &phone.me).await.unwrap()
    };
    let ((link, _), dialed) = tokio::join!(accept, dial);
    phone.engine.add_link(dialed).await.unwrap();
    pc.on_link(link, origin).await;
    heard(pc, rx, |e| matches!(e, Event::LinkUp { .. })).await;
}

async fn heard(pc: &mut RuntimeActor, rx: &mut Inbound, stop: impl Fn(&Event) -> bool) {
    let wait = async {
        loop {
            let (key, event) = rx.core.recv().await.unwrap();
            let done = stop(&event);
            pc.on_core_event(key, event);
            if done { return; }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait).await.expect("the PC heard nothing");
}

async fn copy(pc: &mut RuntimeActor, text: &str) {
    pc.on_local_clip(CLIP_TEXT, Zeroizing::new(text.as_bytes().to_vec()));
}

async fn sync(pc: &mut RuntimeActor, on: bool) {
    let command = Command::ReceiveSettings { trusted: true, background: true, clipboard: on, skip: true };
    pc.on_command(command).await;
}

async fn setup(tag: &str) -> (RuntimeActor, Inbound, Phone, std::path::PathBuf) {
    let (mut pc, rx, dir) = actor(tag, &[]);
    let phone = Phone::new(&pc, dir.join("phone"));
    let key = *phone.keys.public();
    pc.store.upsert_peer(key, "Tarek's phone".into()).unwrap();
    pc.ctx.peers.lock().unwrap().add(key);
    sync(&mut pc, true).await;
    (pc, rx, phone, dir)
}

#[tokio::test(flavor = "multi_thread")]
async fn text_still_arrives_after_sync_was_turned_off_and_on() {
    let (mut pc, mut rx, mut phone, dir) = setup("clip-toggle").await;
    relink(&mut pc, &mut rx, &phone).await;
    for text in ["one", "two"] {
        copy(&mut pc, text).await;
        assert_eq!(phone.clip().await.as_deref(), Some(text));
    }
    sync(&mut pc, false).await;
    copy(&mut pc, "private").await;
    sync(&mut pc, true).await;
    relink(&mut pc, &mut rx, &phone).await;
    copy(&mut pc, "three").await;
    assert_eq!(phone.clip().await.as_deref(), Some("three"), "and nothing copied while it was off");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn text_copied_while_the_phone_is_away_arrives_when_it_is_back() {
    let (mut pc, mut rx, mut phone, dir) = setup("clip-away").await;
    copy(&mut pc, "older").await;
    copy(&mut pc, "newest").await;
    relink(&mut pc, &mut rx, &phone).await;
    assert_eq!(phone.clip().await.as_deref(), Some("newest"));
    assert_eq!(phone.clip().await, None, "once, and only the newest");
    let _ = std::fs::remove_dir_all(dir);
}

/// As large as a real screenshot: smaller ones hid that the phone dropped the rest.
#[tokio::test(flavor = "multi_thread")]
async fn text_and_a_real_screenshot_cross_both_ways() {
    let (mut pc, mut rx, mut phone, dir) = setup("clip-both").await;
    phone.me.caps = lintel_core::connect::local_caps();
    relink(&mut pc, &mut rx, &phone).await;
    let key = *phone.keys.public();
    let mut png = vec![7; 3 << 20];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    for (kind, bytes) in [(CLIP_TEXT, "نص".as_bytes().to_vec()), (CLIP_PNG, png)] {
        phone.engine.send_clip(kind, Zeroizing::new(bytes.clone())).await.unwrap();
        heard(&mut pc, &mut rx, |e| matches!(e, Event::Clip { .. })).await;
        assert!(!pc.clipboard.may_send(&key, kind, &bytes), "the PC took it, and does not send it back");
        let mut other = bytes;
        other.push(b'!');
        pc.on_local_clip(kind, Zeroizing::new(other.clone()));
        let next = async {
            loop {
                if let Some(Event::Clip { bytes, .. }) = phone.events.recv().await { return bytes; }
            }
        };
        let got = tokio::time::timeout(Duration::from_secs(10), next).await.expect("the phone got nothing");
        assert!(got[..] == other[..]);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The code on screen is used up, and the stage shows the device it brought.
#[tokio::test(flavor = "multi_thread")]
async fn a_scanned_code_closes_its_sheet() {
    let (mut pc, mut rx, dir) = actor("scanned", &[]);
    let phone = Phone::new(&pc, dir.join("phone"));
    let key = *phone.keys.public();
    pc.ctx.peers.lock().unwrap().add(key);
    pc.on_command(Command::SheetChanged(Sheet::Connect)).await;
    assert!(pc.ctx.mode.lock().unwrap().is_open());
    relink_as(&mut pc, &mut rx, &phone, LinkOrigin::Qr).await;
    let live = pc.model.live.clone().unwrap();
    assert_eq!((live.open_sheet, live.selected_device), (Some(Sheet::None), Some(0)));
    assert!(!pc.ctx.mode.lock().unwrap().is_open(), "nobody else can pair now");
    let _ = std::fs::remove_dir_all(dir);
}
