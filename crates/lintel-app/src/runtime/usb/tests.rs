//! The cable against a stand-in for the ADB server. No test touches a real one.

use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::adb::{follow, parse_devices, tunnel};
use super::{AGAIN, End, Phone, SETTLE, id_of};

async fn request(stream: &mut TcpStream) -> String {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await.unwrap();
    let len = usize::from_str_radix(std::str::from_utf8(&len).unwrap(), 16).unwrap();
    let mut text = vec![0; len];
    stream.read_exact(&mut text).await.unwrap();
    String::from_utf8(text).unwrap()
}

#[test]
fn only_ready_phones_on_the_cable_count() {
    let list = "c344991b\tdevice\nOFF1\toffline\nNEW\tunauthorized\n192.168.1.7:5555\tdevice\n\
                adb-X._adb-tls-connect._tcp\tdevice\nemulator-5554\tdevice\n";
    assert_eq!(parse_devices(list), ["c344991b"]);
    assert!(parse_devices("").is_empty() && parse_devices("junk").is_empty());
}

#[tokio::test]
async fn a_tunnel_carries_bytes_and_a_closed_app_is_an_error() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = server.local_addr().unwrap();
    let served = tokio::spawn(async move {
        let (mut s, _) = server.accept().await.unwrap();
        assert_eq!(request(&mut s).await, "host:transport:c344991b");
        s.write_all(b"OKAY").await.unwrap();
        assert_eq!(request(&mut s).await, "localabstract:online.ta13.lintel.usb");
        s.write_all(b"OKAY").await.unwrap();
        let mut ping = [0u8; 4];
        s.read_exact(&mut ping).await.unwrap();
        s.write_all(&ping).await.unwrap();
        let (mut s, _) = server.accept().await.unwrap();
        request(&mut s).await;
        s.write_all(b"OKAY").await.unwrap();
        request(&mut s).await;
        s.write_all(b"FAIL0006closed").await.unwrap();
    });
    let name = "localabstract:online.ta13.lintel.usb";
    let mut stream = tunnel(addr, "c344991b", name).await.unwrap();
    stream.write_all(b"NOIS").await.unwrap();
    let mut echo = [0u8; 4];
    stream.read_exact(&mut echo).await.unwrap();
    assert_eq!(&echo, b"NOIS");
    assert_eq!(tunnel(addr, "c344991b", name).await.unwrap_err().to_string(), "closed");
    served.await.unwrap();
}

#[tokio::test]
async fn nothing_but_loopback_and_no_odd_targets() {
    assert!(tunnel("192.168.1.10:5037".parse().unwrap(), "A", "tcp:1").await.is_err());
    assert!(tunnel("127.0.0.1:1".parse().unwrap(), "A B", "tcp:1").await.is_err());
}

#[tokio::test]
async fn a_cable_is_seen_when_it_comes_and_goes() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (tx, mut phones) = watch::channel(Vec::new());
    let following = tokio::spawn(follow(server.local_addr().unwrap(), tx));
    let (mut s, _) = server.accept().await.unwrap();
    assert_eq!(request(&mut s).await, "host:track-devices");
    s.write_all(b"OKAY0000").await.unwrap();
    s.write_all(b"0010c344991b\tdevice\n").await.unwrap();
    phones.changed().await.unwrap();
    assert_eq!(*phones.borrow_and_update(), ["c344991b"]);
    // The server went away: so did every phone on it.
    drop(s);
    phones.changed().await.unwrap();
    assert!(phones.borrow().is_empty());
    following.abort();
}

#[test]
fn peers_take_turns_until_one_answers() {
    let (a, b, now) = (([1; 32], true), ([2; 32], false), Instant::now());
    let (mut phone, both) = (Phone::default(), vec![a, b]);
    assert_eq!(phone.pick(&both, now), Some(a));
    assert_eq!(phone.pick(&both, now), None, "one try at a time");
    phone.done(a.0, End::Refused, now);
    assert_eq!(phone.pick(&both, now), None);
    let now = now + AGAIN;
    assert_eq!(phone.pick(&both, now), Some(b));
    phone.done(b.0, End::Linked, now);
    assert_eq!(phone.pick(&both, now + SETTLE - Duration::from_millis(1)), None);
    // Its lane is gone: the same one first, also after the app was closed.
    assert_eq!(phone.pick(&both, now + SETTLE), Some(b));
    phone.done(b.0, End::Closed, now + SETTLE);
    assert_eq!(phone.pick(&both, now + SETTLE + AGAIN), Some(b));
    assert_eq!(phone.pick(&vec![a], now + SETTLE + AGAIN), None, "busy");
}

#[test]
fn rows_have_steady_and_distinct_ids() {
    assert_eq!(id_of("A", "x"), id_of("A", "x"));
    assert_ne!(id_of("A", "x"), id_of("B", "x"));
    assert_ne!(id_of("A", "x"), id_of("A", "y"));
}
