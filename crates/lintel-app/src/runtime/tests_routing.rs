//! Regressions for command routing: prompts, drops, offers and unpair.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lintel_core::Event;
use lintel_core::net::listen;
use lintel_proto::TransportChannel;
use tokio::sync::mpsc::{self, error::TryRecvError};

use crate::drop::Payload;
use crate::drop::mini::mini_command;
use crate::port::{Channel, Command, DeviceId, State};
use crate::runtime::actor::{Inbound, RuntimeActor, TraySource};
use crate::runtime::discovery::DiscoveredPeer;
use crate::runtime::net_if::LocalInterface;
use crate::runtime::pairing::{LinkOrigin, accept_connection};
use crate::runtime::sas::{SasPrompt, dial_sas};
use crate::runtime::store::{IdentityStore, ReceivePrefs};
use crate::{DeviceInfo, Sheet};

pub(super) const A: [u8; 32] = [0xA1; 32];
pub(super) const B: [u8; 32] = [0xB2; 32];

pub(super) fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lintel-route-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// An actor with paired peers, a temp vault and no interfaces or sockets.
pub(super) fn actor(tag: &str, peers: &[[u8; 32]]) -> (RuntimeActor, Inbound, PathBuf) {
    let dir = temp(tag);
    let mut store = IdentityStore::load_or_create(dir.join("vault.dpapi")).unwrap();
    for (i, key) in peers.iter().enumerate() {
        store.upsert_peer(*key, format!("peer-{i}")).unwrap();
    }
    let shared = Arc::new(Mutex::default());
    let (actor, rx) = RuntimeActor::new(store, dir.join("inbox"), Vec::new(), shared, Arc::new(|| {}));
    (actor, rx, dir)
}

fn show(id: u64) -> (SasPrompt, mpsc::Receiver<bool>) {
    let (answer_tx, rx) = mpsc::channel(1);
    let prompt = SasPrompt::Show {
        attempt_id: id,
        code: format!("{id:06}"),
        channel: Channel::Wifi,
        guest: false,
        deadline: Instant::now() + Duration::from_secs(60),
        answer_tx,
    };
    (prompt, rx)
}

#[tokio::test(flavor = "multi_thread")]
async fn raced_sas_prompt_cannot_take_the_shown_codes_answer() {
    let (mut a, _rx, dir) = actor("sas-race", &[]);
    a.on_sheet_changed(Sheet::Sas).await;
    let (first, mut first_rx) = show(1);
    let (second, mut second_rx) = show(2);
    a.on_sas_prompt(first);
    a.on_sas_prompt(second);
    assert_eq!(second_rx.try_recv(), Err(TryRecvError::Disconnected));
    assert_eq!(a.sas.as_ref().unwrap().code, "000001");

    // A mismatched id, or a stale end notice, changes nothing.
    a.on_command(Command::SasAnswer { attempt_id: 2, matched: true }).await;
    a.on_sas_prompt(SasPrompt::Ended { attempt_id: 2 });
    assert!(first_rx.try_recv().is_err());
    assert_eq!(a.sas.as_ref().unwrap().phase, 0);

    a.on_command(Command::SasAnswer { attempt_id: 1, matched: true }).await;
    assert_eq!(first_rx.try_recv(), Ok(true));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drop_sends_only_its_payload_to_its_device() {
    let (mut a, _rx, dir) = actor("send", &[A, B]);
    a.ensure_engine(B, Channel::Wifi);
    let [x, y] = ["x.jpg", "y.jpg"].map(|name| {
        let file = dir.join(name);
        std::fs::write(&file, b"x").unwrap();
        file
    });
    let drop_on = |peer_key, file: &PathBuf| Command::SendTo {
        peer_key,
        payload: Payload::Files(vec![file.clone()]),
    };
    a.on_command(Command::SelectDevice(Some(DeviceId::Paired(A)))).await;
    // A is offline: its file waits, and must not travel with the next drop.
    a.on_command(drop_on(A, &x)).await;
    a.on_command(drop_on(B, &y)).await;
    assert!(a.peers[&B].active_transfer.is_some());
    assert_eq!(a.tray.len(), 1);
    assert!(matches!(&a.tray[0], TraySource::File(path, ..) if *path == x));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mini_target_row_drop_names_that_rows_peer() {
    let row = |key| DeviceInfo {
        id: DeviceId::Paired(key).encode().into(),
        paired: true,
        ..Default::default()
    };
    let rows = [row(A), row(B)];
    let text = || Payload::Text("hi".into());
    let to_b = Command::SendTo { peer_key: B, payload: text() };
    assert_eq!(mini_command(60.0, &rows, text()), to_b);
    // The "Add to tray" row only queues.
    assert_eq!(mini_command(120.0, &rows, text()), Command::AddText("hi".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_dial_ends_the_card_instead_of_waiting() {
    let (mut a, mut rx, dir) = actor("dial", &[]);
    let closed = listen("127.0.0.1:0".parse().unwrap()).unwrap().local_addr().unwrap();
    a.ifaces = vec![LocalInterface {
        ip: closed.ip(), prefix: 8, channel: Channel::Wifi, name: "lo".into(),
    }];
    a.discovered = vec![DiscoveredPeer {
        ephemeral_id: [3; 16], addr: closed, channel: Channel::Wifi, last_seen: Instant::now(),
    }];
    a.on_command(Command::PairWith { nearby_id: [3; 16] }).await;
    a.on_sas_prompt(rx.sas.recv().await.unwrap());
    assert_eq!(a.sas.as_ref().unwrap().phase, 3);
    assert!(!a.ctx.mode.lock().unwrap().is_open());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn offer_answer_removes_exactly_the_named_offer() {
    let (mut a, _rx, dir) = actor("offer", &[A, B]);
    let prefs = ReceivePrefs { trusted: false, ..Default::default() };
    a.store.set_prefs(prefs).unwrap();
    for key in [A, B] {
        a.ensure_engine(key, Channel::Wifi);
        let title = "t".into();
        a.on_core_event(key, Event::Offered { transfer: 1, title, entries: 1, bytes: 1 });
    }
    assert_eq!(a.active_sheet, Sheet::Offer);
    a.on_command(Command::Accept { peer_key: B, transfer_id: 1, conflict: 0 }).await;
    assert_eq!(a.offers.len(), 1);
    assert_eq!(a.offers[0].peer_key, A);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn pc_first_match_waits_for_the_phone_and_pairs() {
    let (mut pc, mut pc_rx, pc_dir) = actor("pc", &[]);
    let (mut phone, mut phone_rx, phone_dir) = actor("phone", &[]);
    pc.on_sheet_changed(Sheet::Sas).await;
    phone.on_sheet_changed(Sheet::Sas).await;
    for matched in [false, true] {
        pc.on_sheet_changed(Sheet::None).await;
        pc.on_sheet_changed(Sheet::Sas).await;
        phone.on_sheet_changed(Sheet::None).await;
        phone.on_sheet_changed(Sheet::Sas).await;
        let listener = listen("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let (ctx, sas_tx) = (phone.ctx.clone(), phone.sas_tx.clone());
        let accept = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            accept_connection(stream, TransportChannel::WifiLan, ctx, sas_tx).await
        });
        let dial = tokio::spawn(dial_sas(
            lintel_core::net::connect(addr), TransportChannel::WifiLan, pc.ctx.clone(), pc.sas_tx.clone(),
        ));
        pc.on_sas_prompt(pc_rx.sas.recv().await.unwrap());
        phone.on_sas_prompt(phone_rx.sas.recv().await.unwrap());
        let id = pc.sas.as_ref().unwrap().id;
        pc.on_command(Command::SasAnswer { attempt_id: id, matched: true }).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!dial.is_finished(), "must wait for the phone");
        assert!(pc.ctx.mode.lock().unwrap().is_open());
        let other = phone.sas.as_ref().unwrap().id;
        phone.on_command(Command::SasAnswer { attempt_id: other, matched }).await;
        let (dialed, accepted) = (dial.await.unwrap(), accept.await.unwrap());
        if matched {
            let (link, attempt) = dialed.unwrap();
            assert_eq!(accepted.unwrap().1, LinkOrigin::Sas(other));
            let key = link.peer_static;
            pc.on_link(link, LinkOrigin::Sas(attempt)).await;
            assert_eq!(pc.sas.as_ref().unwrap().phase, 2);
            assert!(pc.is_paired(&key));
        } else {
            assert!(dialed.is_err() && accepted.is_err());
            pc.on_sas_prompt(pc_rx.sas.recv().await.unwrap());
            phone.on_sas_prompt(phone_rx.sas.recv().await.unwrap());
            assert_eq!(pc.sas.as_ref().unwrap().phase, 3);
            assert_eq!(pc.model.state, State::Idle);
            assert!(pc.store.peers().is_empty());
        }
    }
    // Cancelling after Match releases the turn instead of holding it for 120 s.
    pc.on_sheet_changed(Sheet::None).await;
    pc.on_sheet_changed(Sheet::Sas).await;
    phone.on_sheet_changed(Sheet::None).await;
    phone.on_sheet_changed(Sheet::Sas).await;
    let listener = listen("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = listener.local_addr().unwrap();
    let (ctx, sas_tx) = (phone.ctx.clone(), phone.sas_tx.clone());
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        accept_connection(stream, TransportChannel::WifiLan, ctx, sas_tx).await
    });
    let dial = tokio::spawn(dial_sas(
        lintel_core::net::connect(addr), TransportChannel::WifiLan, pc.ctx.clone(), pc.sas_tx.clone(),
    ));
    pc.on_sas_prompt(pc_rx.sas.recv().await.unwrap());
    let id = pc.sas.as_ref().unwrap().id;
    pc.on_command(Command::SasAnswer { attempt_id: id, matched: true }).await;
    pc.on_sheet_changed(Sheet::None).await;
    let done = tokio::time::timeout(Duration::from_secs(2), dial).await;
    assert!(done.expect("cancel ends the attempt").unwrap().is_err());
    assert_eq!(pc.ctx.sas_gate.available_permits(), 1);
    let _ = std::fs::remove_dir_all(pc_dir);
    let _ = std::fs::remove_dir_all(phone_dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn unpair_revokes_trust_and_forgets_the_peer() {
    let (mut a, _rx, dir) = actor("unpair", &[A, B]);
    a.ensure_engine(A, Channel::Wifi);
    a.on_core_event(A, Event::LinkUp { link: 1, channel: TransportChannel::WifiLan });
    a.on_command(Command::SelectDevice(Some(DeviceId::Paired(A)))).await;
    a.on_command(Command::Unpair { peer_key: A }).await;
    assert!(!a.is_paired(&A) && a.is_paired(&B));
    assert!(a.peers.is_empty() && a.selected.is_none());
    assert!(a.model.routes.iter().all(|r| r.links.is_empty()));
    // Renaming the removed key must not pair it again.
    a.on_command(Command::Rename { peer_key: A, name: "x".into() }).await;
    let stored = IdentityStore::load_or_create(dir.join("vault.dpapi")).unwrap();
    assert_eq!(stored.peers().len(), 1);
    assert_eq!(stored.peers()[0].static_key, B);
    let _ = std::fs::remove_dir_all(dir);
}
