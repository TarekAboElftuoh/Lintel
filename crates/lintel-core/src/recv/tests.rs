use std::fs::File;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Instant;

use lintel_proto::RelPath;
use lintel_proto::manifest::MAX_PATH_BYTES;

use super::*;
use crate::integrity::{file_root, leaf_hash};
use crate::leases::LEASE_TTL;
use crate::storage::FileSink;
use crate::wire::Done;
use crate::wire::WireEntry;

const PEER: [u8; 32] = [2; 32];

fn receiver(name: &str, leases: &Arc<LeaseTable>) -> (Receiver, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lintel-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let auto = Some(Conflict::KeepBoth);
    let rx = Receiver::new([1; 32], PEER, dir.clone(), Arc::clone(leases), auto);
    (rx, dir)
}

fn folder(path: &str) -> WireEntry {
    WireEntry {
        path: path.into(),
        file: None,
    }
}

/// Offers transfer `OFFER_ID` and lists `entries`.
fn offered(rx: &mut Receiver, entries: Vec<WireEntry>) -> (Events, mpsc::Receiver<Event>) {
    let (mut events, seen) = Events::new();
    let mut out = Outbox::new();
    let offer = Body::Offer {
        entries: 0,
        bytes: 0,
        title: "t".into(),
    };
    for body in [offer, Body::Manifest(entries)] {
        let msg = Message::new(ID, 0, 0, body);
        rx.on_message(1, msg, &mut out, &mut events).unwrap();
    }
    (events, seen)
}

/// The peer has the larger key, so its ids carry bit 31.
const ID: u32 = 1 << 31 | 7;

use tokio::sync::mpsc;

#[test]
fn a_lost_lease_ends_the_transfer_and_drop_releases() {
    let leases = Arc::default();
    let (mut rx, dir) = receiver("lease", &leases);
    let (mut events, _seen) = offered(&mut rx, vec![folder("payload")]);
    let root = dir.clone();
    let later = Instant::now() + LEASE_TTL + LEASE_TTL;
    assert!(leases.acquire(&root, "payload", 99, later));
    let mut out = Outbox::new();
    rx.reacquire_leases(&mut out, &mut events);
    assert!(!rx.is_active(ID));
    let busy = Body::Error {
        code: Code::Busy as u16,
    };
    assert!(out.iter().any(|(_, m)| m.body == busy));

    leases.release(99);
    let (mut other, other_dir) = receiver("lease-drop", &leases);
    offered(&mut other, vec![folder("payload")]);
    assert!(!leases.acquire(&other_dir, "payload", 99, Instant::now()));
    drop(other);
    assert!(leases.acquire(&other_dir, "payload", 99, Instant::now()));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other_dir);
}

#[test]
fn path_memory_is_capped_across_transfers() {
    let leases = Arc::default();
    let (mut rx, dir) = receiver("budget", &leases);
    let (mut events, _seen) = offered(&mut rx, vec![folder("a")]);
    let huge = folder(&"x".repeat(MAX_PATH_BYTES));
    assert_eq!(rx.add_entry(ID, &huge, &mut events), Err(Code::Limit));
    let _ = std::fs::remove_dir_all(dir);
}

/// A verified file waits for its flush, and nothing is committed without one.
#[test]
fn a_flush_is_queued_once_and_ignored_after_an_abort() {
    let leases = Arc::default();
    let (mut rx, dir) = receiver("flush", &leases);
    let file = WireEntry {
        path: "a.bin".into(),
        file: Some((3, 0)),
    };
    let (mut events, _seen) = offered(&mut rx, vec![file]);
    let digest = leaf_hash(b"abc");
    let root = file_root([&digest]);
    let mut out = Outbox::new();
    for body in [
        Body::Range(b"abc".to_vec()),
        Body::Done(Done::Leaf(digest)),
        Body::Done(Done::File(root)),
        Body::Done(Done::File(root)),
    ] {
        let msg = Message::new(ID, 0, 0, body);
        rx.on_message(1, msg, &mut out, &mut events).unwrap();
    }
    let committed = |out: &Outbox| {
        let status = ack::COMMITTED;
        out.iter()
            .any(|(_, m)| m.body == Body::Ack { len: 3, status })
    };
    let (ticket, handle) = rx.next_sync(&mut out, &mut events).unwrap();
    assert!(rx.next_sync(&mut out, &mut events).is_none());
    assert!(!committed(&out) && !dir.join("a.bin").exists());
    rx.abort(ID, &mut out, &mut events);
    rx.synced(ticket, handle.sync_all(), &mut out, &mut events);
    assert!(!committed(&out));
    drop(handle);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

/// Refuses every file, and counts how often it was asked.
#[derive(Default)]
struct Refusing(AtomicUsize);

impl FileSink for Refusing {
    fn open(&self, _: u32, _: &RelPath) -> std::io::Result<File> {
        self.0.fetch_add(1, SeqCst);
        Err(std::io::ErrorKind::AlreadyExists.into())
    }
}

#[test]
fn a_refused_empty_file_is_asked_for_once() {
    let leases = Arc::default();
    let (mut rx, dir) = receiver("refused", &leases);
    rx.auto_accept = None;
    let (mut events, _seen) = offered_to_sink(&mut rx);
    let sink = Arc::new(Refusing::default());
    let mut out = Outbox::new();
    rx.accept_into(ID, sink.clone(), &mut out, &mut events);
    let empty = WireEntry {
        path: "a.bin".into(),
        file: Some((0, 0)),
    };
    for body in [
        Body::Manifest(vec![empty]),
        Body::Done(Done::File(file_root([]))),
    ] {
        let msg = Message::new(ID, 0, 0, body);
        rx.on_message(1, msg, &mut out, &mut events).unwrap();
    }
    assert!(rx.next_sync(&mut out, &mut events).is_none());
    assert_eq!(sink.0.load(SeqCst), 1);
    let code = Code::Exists as u16;
    assert!(out.iter().any(|(_, m)| m.body == Body::Error { code }));
    let _ = std::fs::remove_dir_all(dir);
}

fn offered_to_sink(rx: &mut Receiver) -> (Events, mpsc::Receiver<Event>) {
    let (mut events, seen) = Events::new();
    let offer = Body::Offer {
        entries: 1,
        bytes: 0,
        title: "t".into(),
    };
    let msg = Message::new(ID, 0, 0, offer);
    rx.on_message(1, msg, &mut Outbox::new(), &mut events)
        .unwrap();
    (events, seen)
}

/// A link that was silent delivers after many other transfers have ended.
#[test]
fn late_frames_of_old_transfers_stay_harmless() {
    let leases = Arc::default();
    let (mut rx, dir) = receiver("tombs", &leases);
    let (mut events, mut seen) = Events::new();
    let offer = || Body::Offer {
        entries: 0,
        bytes: 0,
        title: "t".into(),
    };
    let mut out = Outbox::new();
    for n in 0..200 {
        for body in [offer(), Body::Abort { code: 1 }] {
            let msg = Message::new(ID + n, 0, 0, body);
            rx.on_message(1, msg, &mut out, &mut events).unwrap();
        }
    }
    while seen.try_recv().is_ok() {}
    for body in [Body::Range(vec![0]), offer()] {
        let msg = Message::new(ID, 0, 0, body);
        let mut out = Outbox::new();
        rx.on_message(1, msg, &mut out, &mut events)
            .expect("no ERROR(12)");
        assert!(matches!(out[0].1.body, Body::Abort { code: 1 }));
    }
    assert!(
        !rx.is_active(ID) && seen.try_recv().is_err(),
        "offered again"
    );
    let _ = std::fs::remove_dir_all(dir);
}
