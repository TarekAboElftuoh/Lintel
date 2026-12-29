//! Links between two sessions.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::thread;

use zeroize::Zeroizing;

use super::{command, tcp, wait_for};
use crate::{bluetooth, session};

/// Listens on `b`, dials from `a`; returns the port.
pub fn connect(a: u64, b: u64) -> u16 {
    assert!(session::command(b, &tcp(2, 1, "127.0.0.1:0")));
    let listening = wait_for(b, 13);
    let port = u16::from_be_bytes([listening[4], listening[5]]);
    let addr = format!("127.0.0.1:{port}");
    assert!(session::command(a, &tcp(1, 2, &addr)));
    port
}

pub fn bluetooth_open(link: u32, dialer: bool) -> Vec<u8> {
    let mut body = 3u32.to_be_bytes().to_vec();
    body.extend_from_slice(&link.to_be_bytes());
    body.push(u8::from(dialer));
    command(3, &body)
}

/// Stands in for Kotlin's two socket pumps until the links die or `done`.
pub fn pump(a: u64, b: u64, link: u32, done: &Arc<AtomicBool>) -> [thread::JoinHandle<()>; 2] {
    [(a, b), (b, a)].map(|(from, to)| {
        let done = Arc::clone(done);
        thread::spawn(move || {
            while !done.load(SeqCst) {
                let Some(data) = bluetooth::to_send(from, link, 4096) else {
                    break;
                };
                let mut rest = &data[..];
                while !rest.is_empty() && !done.load(SeqCst) {
                    let chunk = || Zeroizing::new(rest.to_vec());
                    let Some(n) = bluetooth::received(to, link, chunk) else {
                        return;
                    };
                    rest = &rest[n..];
                }
            }
        })
    })
}
