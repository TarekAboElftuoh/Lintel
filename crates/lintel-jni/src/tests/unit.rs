use std::net::SocketAddr;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use lintel_core::{CoreError, Event};
use lintel_crypto::CryptoError;

use zeroize::Zeroizing;

use super::support::bluetooth_open;
use super::{Pair, command, config, keypair, raw_config, tcp, wait_for};
use crate::events::Notice;
use crate::notices::{CAPACITY, Notices};
use crate::poll::Outbound;
use crate::table::HandleTable;
use crate::{bluetooth, codec, ffi, listen, session, spool};

#[test]
fn ids_are_never_reused() {
    let table = Arc::new(HandleTable::<u32>::default());
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let table = Arc::clone(&table);
            thread::spawn(move || {
                (0..500)
                    .map(|i| {
                        let id = table.insert(i).unwrap();
                        assert!(table.remove(id).is_some());
                        assert!(table.get(id).is_none());
                        id
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let mut ids: Vec<u64> = threads
        .into_iter()
        .flat_map(|t| t.join().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, (1..=4000).collect::<Vec<_>>());
}

#[test]
fn a_panic_becomes_the_fallback() {
    assert_eq!(ffi::boundary(-1, || -> i32 { panic!("boom") }), -1);
    assert_eq!(ffi::boundary(-1, || 5), 5);
}

#[test]
fn ranges_are_bounded() {
    assert_eq!(ffi::range(8, 0, 8), Some((0, 8)));
    assert_eq!(ffi::range(8, 8, 0), Some((8, 0)));
    for (offset, length) in [(0, 9), (9, 0), (-1, 1), (1, -1), (i32::MAX, i32::MAX)] {
        assert_eq!(ffi::range(8, offset, length), None);
    }
}

#[test]
fn malformed_input_is_refused() {
    let good = config(&keypair(), &keypair(), &std::env::temp_dir());
    assert!(codec::settings(&good).is_some());
    for cut in 0..good.len() {
        assert!(codec::settings(&good[..cut]).is_none());
    }
    assert!(codec::settings(&[&good[..], &[0]].concat()).is_none());
    assert_eq!(session::start(&[]), 0);
    for id in [0x8000_0000u32, u32::MAX] {
        let parsed = codec::command(&command(8, &id.to_be_bytes()));
        assert!(matches!(parsed, Some(codec::Command::Abort(got)) if got == id));
    }
    assert!(codec::command(&command(8, &[0; 5])).is_none());
    assert!(codec::command(&command(99, &[])).is_none());
    assert!(codec::command(&tcp(1, 1, "not an address")).is_none());
    assert!(matches!(
        codec::command(&command(19, &7u32.to_be_bytes())),
        Some(codec::Command::CancelStaged(7))
    ));
    let mut disc = 5u32.to_be_bytes().to_vec();
    disc.extend_from_slice(&9u32.to_be_bytes());
    assert!(matches!(
        codec::command(&command(20, &disc)),
        Some(codec::Command::DiscardFile(5, 9))
    ));
    // Op 15 (QrPair) rejects zero pc_static or zero psk.
    let qr = |pc: [u8; 32], psk: [u8; 32]| {
        let mut body = tcp(15, 1, "127.0.0.1:4444");
        body.extend_from_slice(&pc);
        body.extend_from_slice(&psk);
        codec::command(&body)
    };
    assert!(qr([0; 32], [1; 32]).is_none());
    assert!(qr([1; 32], [0; 32]).is_none());
    assert!(qr([1; 32], [2; 32]).is_some());
}

#[test]
fn an_identity_that_does_not_hang_together_is_refused() {
    let (me, peer) = (keypair(), keypair());
    let (private, public, other) = (me.private().expose(), me.public(), peer.public());
    let dir = std::env::temp_dir();
    let accepted = |flags, keys| codec::settings(&raw_config(flags, keys, &dir)).is_some();
    assert!(accepted(3, [private, public, other]));
    assert!(accepted(8, [private, public, other]));
    assert!(accepted(4, [private, public, &[0; 32]]));
    let refused: [(u8, [&[u8; 32]; 3]); 7] = [
        (3, [private, other, other]),
        (3, [&[0; 32], public, other]),
        (3, [private, &[0; 32], other]),
        (3, [private, public, public]),
        (3, [private, public, &[0; 32]]),
        (4, [private, public, other]),
        (16, [private, public, other]),
    ];
    for (i, (flags, keys)) in refused.into_iter().enumerate() {
        assert!(!accepted(flags, keys), "case {i}");
    }
}

#[test]
fn failed_bluetooth_handshakes_free_their_links() {
    let pair = Pair::new("evict");
    let open = |link| session::command(pair.b, &bluetooth_open(link, false));
    assert!((1..=4).all(open));
    assert!(!open(5), "four links at most");
    for link in 1..=4 {
        // Not a preface.
        let junk = || Zeroizing::new(vec![0; 64]);
        assert!(bluetooth::received(pair.b, link, junk).is_some());
    }
    for _ in 1..=4 {
        wait_for(pair.b, 15);
    }
    assert!(bluetooth::to_send(pair.b, 1, 16).is_none());
    assert!((1..=4).all(open), "the numbers are free again");
}

#[test]
fn a_failing_source_has_to_wait() {
    let now = Instant::now();
    let from: SocketAddr = "10.9.8.7:1000".parse().unwrap();
    let neighbour: SocketAddr = "10.9.8.6:1000".parse().unwrap();
    assert!(listen::admitted(from, now));
    listen::judge(from, &Err(CoreError::Deadline), now);
    assert!(!listen::admitted(from, now));
    assert!(listen::admitted(neighbour, now));
    assert!(listen::admitted(from, now + Duration::from_secs(2)));
    let busy = Err(CoreError::Crypto(CryptoError::Busy));
    listen::judge(neighbour, &busy, now);
    assert!(listen::admitted(neighbour, now));
}

#[test]
fn an_unread_report_queue_stays_bounded() {
    let notices = Notices::default();
    for request in 0..CAPACITY as u32 + 3 {
        notices.push(Notice::RequestFailed(request));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let oldest = runtime.block_on(notices.next());
    assert!(matches!(oldest, Notice::RequestFailed(3)));
}

#[test]
fn files_waiting_to_be_saved_are_never_evicted() {
    let notices = Notices::default();
    let total = CAPACITY as u32 + 200;
    notices.push(Notice::RequestFailed(0));
    for file in 0..total {
        let ready = Notice::FileReady {
            transfer: 1,
            file,
            size: 0,
            path: String::new(),
        };
        notices.push(ready);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    for expected in 0..total {
        let next = runtime.block_on(notices.next());
        assert!(matches!(next, Notice::FileReady { file, .. } if file == expected));
    }
}

#[test]
fn unread_clipboard_is_wiped_with_the_session() {
    // The type is what wipes: this stops compiling if it changes.
    fn wiped(event: &Event) -> Option<&Zeroizing<Vec<u8>>> {
        match event {
            Event::Clip { bytes, .. } => Some(bytes),
            _ => None,
        }
    }
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let clip = Event::Clip {
        kind: 1,
        bytes: Zeroizing::new(b"secret".to_vec()),
    };
    assert!(wiped(&clip).is_some());
    tx.try_send(clip).unwrap();
    drop(Outbound {
        engine: Some(rx),
        closed: false,
    });
    assert!(tx.is_closed());
    assert_eq!(tx.capacity(), tx.max_capacity(), "drained");
}

#[test]
fn only_dead_processes_lose_their_spools() {
    let inbox = std::env::temp_dir().join(format!("lintel-jni-spool-{}", std::process::id()));
    let current = spool::spool_dir(&inbox).unwrap();
    let stale = inbox.join(".spool-0000000000000000-0000000000000000");
    let other = inbox.join(".spool-mine");
    for dir in [&current, &stale, &other] {
        std::fs::create_dir_all(dir).unwrap();
    }
    spool::spool_dir(&inbox).unwrap();
    assert!(current.exists() && other.exists() && !stale.exists());
    std::fs::remove_dir_all(inbox).unwrap();
}
