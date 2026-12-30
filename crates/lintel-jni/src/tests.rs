use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use lintel_crypto::StaticKeypair;
use zeroize::Zeroizing;

use crate::{bluetooth, codec, poll, session};

mod files;
mod hotplug;
mod moves;
mod pairing;
mod support;
mod unit;

use support::{bluetooth_open, connect, pump};

fn text(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    out.extend_from_slice(value.as_bytes());
}

/// Clipboard and auto-accept.
const PLAIN: u8 = 3;

fn keypair() -> StaticKeypair {
    StaticKeypair::generate().unwrap()
}

fn raw_config(flags: u8, keys: [&[u8; 32]; 3], inbox: &Path) -> Vec<u8> {
    let mut out = vec![codec::VERSION, flags];
    keys.iter().for_each(|k| out.extend_from_slice(*k));
    out.extend_from_slice(&0u64.to_be_bytes());
    text(&mut out, "test");
    text(&mut out, inbox.to_str().unwrap());
    out
}

fn config(keys: &StaticKeypair, peer: &StaticKeypair, inbox: &Path) -> Vec<u8> {
    let keys = [keys.private().expose(), keys.public(), peer.public()];
    raw_config(PLAIN, keys, inbox)
}

struct Pair {
    a: u64,
    b: u64,
    dir: std::path::PathBuf,
}

impl Pair {
    fn new(name: &str) -> Self {
        Self::with(name, PLAIN)
    }

    fn with(name: &str, flags: u8) -> Self {
        let dir = std::env::temp_dir().join(format!("lintel-jni-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        let keys = [keypair(), keypair()];
        let start = |me: &StaticKeypair, peer: &StaticKeypair| {
            let both = [me.private().expose(), me.public(), peer.public()];
            session::start(&raw_config(flags, both, &dir.join("in")))
        };
        let a = start(&keys[0], &keys[1]);
        let b = start(&keys[1], &keys[0]);
        assert!(a != 0 && b != 0 && a != b);
        Self { a, b, dir }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        session::stop(self.a);
        session::stop(self.b);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The body of the next event with `tag`. Drops all others.
fn wait_for(id: u64, tag: u8) -> Vec<u8> {
    wait_any(id, &[tag]).1
}

/// The next event with one of `tags`, for those that come in any order.
fn wait_any(id: u64, tags: &[u8]) -> (u8, Vec<u8>) {
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if let Some(event) = poll::poll(id, Duration::from_millis(100))
            && tags.contains(&event[1])
        {
            return (event[1], event[2..].to_vec());
        }
    }
    panic!("no event {tags:?}");
}

fn command(op: u8, body: &[u8]) -> Vec<u8> {
    [&[codec::VERSION, op], body].concat()
}

fn tcp(op: u8, request: u32, addr: &str) -> Vec<u8> {
    let mut body = request.to_be_bytes().to_vec();
    body.push(1);
    text(&mut body, addr);
    command(op, &body)
}

fn send(request: u32, path: &Path) -> Vec<u8> {
    let mut body = request.to_be_bytes().to_vec();
    text(&mut body, "title");
    body.extend_from_slice(&1u16.to_be_bytes());
    text(&mut body, path.to_str().unwrap());
    command(5, &body)
}

fn transfer_a_file(pair: &Pair) {
    let source = pair.dir.join("hello.bin");
    let content = vec![7u8; 300_000];
    std::fs::write(&source, &content).unwrap();
    assert!(session::command(pair.a, &send(9, &source)));
    wait_for(pair.a, 14);
    wait_for(pair.b, 10);
    assert_eq!(
        std::fs::read(pair.dir.join("in/hello.bin")).unwrap(),
        content
    );
}

#[test]
fn files_and_clipboard_cross_a_tcp_link() {
    let pair = Pair::new("tcp");
    connect(pair.a, pair.b);
    wait_for(pair.a, 18);
    wait_for(pair.b, 18);
    transfer_a_file(&pair);
    assert!(session::command(pair.a, &command(11, b"\x01copied")));
    assert_eq!(wait_for(pair.b, 12), b"\x01copied");
    // A screenshot as a phone makes them, through the same door as Kotlin's.
    let mut shot = b"\x02\x89PNG\r\n\x1a\n".to_vec();
    shot.extend((0..5u32 << 20).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8));
    assert!(session::command(pair.a, &command(11, &shot)));
    assert!(wait_for(pair.b, 12) == shot);
}

#[test]
fn files_cross_a_pumped_bluetooth_link() {
    let pair = Pair::new("bt");
    let open = |dialer| bluetooth_open(u32::MAX, dialer);
    assert!(session::command(pair.b, &open(false)));
    assert!(session::command(pair.a, &open(true)));
    assert!(!session::command(pair.a, &open(true)), "link number in use");
    let done = Arc::new(AtomicBool::new(false));
    let pumps = pump(pair.a, pair.b, u32::MAX, &done);
    let ready = wait_for(pair.a, 18);
    wait_for(pair.b, 18);
    transfer_a_file(&pair);
    // The engine drops the link: the dead pipe frees its number by itself.
    assert!(session::command(pair.a, &command(12, &ready[4..8])));
    wait_for(pair.a, 3);
    for pump in pumps {
        pump.join().unwrap();
    }
    assert!(session::command(pair.a, &open(true)));
    done.store(true, SeqCst);
}

#[test]
fn stop_wakes_a_blocked_poll_and_ids_stay_dead() {
    let pair = Pair::new("stop");
    let id = pair.a;
    let poller = thread::spawn(move || {
        let began = Instant::now();
        let event = poll::poll(id, Duration::from_secs(60));
        (event.is_none(), began.elapsed())
    });
    thread::sleep(Duration::from_millis(200));
    session::stop(id);
    session::stop(id);
    let (none, waited) = poller.join().unwrap();
    assert!(none && waited < Duration::from_secs(10));
    assert!(!session::command(id, &command(8, &1u32.to_be_bytes())));
    assert!(bluetooth::received(id, 1, || unreachable!("read before the check")).is_none());
    assert!(bluetooth::to_send(id, 1, 8).is_none());
}

#[test]
fn calls_racing_stop_fail_cleanly() {
    let open = command(3, &[0, 0, 0, 1, 0, 0, 0, 1, 1]);
    for round in 0..10 {
        let pair = Pair::new(&format!("race{round}"));
        let id = pair.a;
        assert!(session::command(id, &open));
        let ready = Arc::new(Barrier::new(5));
        let callers: Vec<_> = (0..4)
            .map(|_| {
                let ready = Arc::clone(&ready);
                thread::spawn(move || {
                    // Proves this thread was inside the session before `stop`.
                    assert!(bluetooth::to_send(id, 1, 16).is_some());
                    ready.wait();
                    while session::get(id).is_some() {
                        session::command(id, &command(8, &1u32.to_be_bytes()));
                        poll::poll(id, Duration::from_millis(1));
                        bluetooth::received(id, 1, || Zeroizing::new(vec![1]));
                        bluetooth::to_send(id, 1, 16);
                    }
                })
            })
            .collect();
        ready.wait();
        thread::sleep(Duration::from_millis(5));
        session::stop(id);
        callers.into_iter().for_each(|t| t.join().unwrap());
        assert!(bluetooth::to_send(id, 1, 16).is_none());
    }
}

#[test]
fn closing_a_link_wakes_a_call_waiting_for_bytes() {
    let pair = Pair::new("close-wakes");
    let id = pair.a;
    // Pairing screens aside, a dialer writes its handshake and then waits.
    assert!(session::command(id, &command(3, &[0, 0, 0, 1, 0, 0, 0, 1, 1])));
    assert!(bluetooth::to_send(id, 1, 64 * 1024).is_some_and(|b| !b.is_empty()));
    let waiter = thread::spawn(move || {
        // The handshake comes in pieces; the call after the last one blocks.
        while bluetooth::to_send(id, 1, 64 * 1024).is_some() {}
        Instant::now()
    });
    thread::sleep(Duration::from_millis(200));
    // Timed from here: when the other thread got to run says nothing.
    let closing = Instant::now();
    assert!(session::command(id, &command(4, &1u32.to_be_bytes())));
    let woke = waiter.join().unwrap();
    assert!(woke >= closing, "it did not wait for the close");
    assert!(woke - closing < Duration::from_secs(5), "{:?}", woke - closing);
    session::stop(id);
}
