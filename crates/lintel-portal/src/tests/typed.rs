//! The six digits that a person types, and offers that change while a browser looks.

use std::time::{Duration, Instant};

use super::{harness, harness_with};
use crate::auth::{Auth, Refused, random_code, random_secret};

fn typed(now: Instant) -> (Auth, String) {
    let code = random_code().unwrap();
    let text = String::from_utf8(code.expose().to_vec()).unwrap();
    (Auth::with_code(random_secret().unwrap(), Some(code), now), text)
}

fn wrong(code: &str) -> &'static [u8] {
    if code == "000000" { b"000001" } else { b"000000" }
}

#[tokio::test]
async fn six_digits_sign_in_once_and_still_need_the_pc() {
    let h = harness(false);
    let code = h.portal.code().to_owned();
    assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
    let first = h.send("POST", "/api/auth", &[], code.as_bytes()).await;
    assert_eq!((first.status, first.text().as_str()), (200, "pending"));
    let cookie = first.header("set-cookie").unwrap().split(';').next().unwrap().to_owned();
    let again = h.send("POST", "/api/auth", &[], code.as_bytes()).await;
    assert_eq!(again.status, 401, "the code is used up");
    let token = h.token();
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let other = h.send("POST", "/api/auth", &[], token.as_bytes()).await;
    assert_eq!(other.status, 401, "and the link with it");
    let files = h.send("GET", "/api/files", &[("Cookie", &cookie)], b"").await;
    assert_eq!(files.status, 403, "the PC said no");
}

#[test]
fn guessing_from_many_addresses_ends_the_code() {
    let now = Instant::now();
    let (auth, code) = typed(now);
    for host in 1..=10 {
        let from = format!("192.168.1.{host}:5000").parse().unwrap();
        assert_eq!(auth.exchange(from, wrong(&code), now), Err(Refused::Unauthorized));
    }
    let honest = "192.168.1.77:5000".parse().unwrap();
    assert_eq!(auth.exchange(honest, code.as_bytes(), now), Err(Refused::Unauthorized));

    let (auth, code) = typed(now);
    let one = "192.168.1.9:5000".parse().unwrap();
    assert!(auth.exchange(one, wrong(&code), now).is_err());
    let wait = Refused::Backoff(Duration::from_secs(1));
    assert_eq!(auth.exchange(one, code.as_bytes(), now), Err(wait), "one address waits");
    assert!(auth.exchange(honest, code.as_bytes(), now).is_ok());
}

#[test]
fn a_code_runs_out_with_its_token() {
    let now = Instant::now();
    let (auth, code) = typed(now);
    let later = now + crate::auth::IDLE_TIMEOUT;
    assert!(auth.is_open(now) && !auth.is_open(later));
    assert!(auth.exchange("192.168.1.9:1".parse().unwrap(), code.as_bytes(), later).is_err());
}

#[tokio::test]
async fn offers_change_under_a_browser_that_looks() {
    let h = harness_with(true, Duration::ZERO, |config, scratch| {
        std::fs::write(scratch.0.join("a.txt"), b"a").unwrap();
        std::fs::write(scratch.0.join("b.txt"), b"bb").unwrap();
        config.offered = vec![scratch.0.join("a.txt")];
    });
    let (cookie, state) = h.settled().await;
    assert_eq!(state, "approved");
    assert_eq!(h.portal.connected(), Some(super::LOOPBACK));
    let cookies = [("Cookie", cookie.as_str())];
    let turn = async || {
        let reply = h.send("GET", "/api/status", &cookies, b"").await;
        reply.header("x-lintel-offers").unwrap().to_owned()
    };
    let list = async || h.send("GET", "/api/files", &cookies, b"").await.text();
    let (before, first) = (turn().await, list().await);
    let paths = ["a.txt", "b.txt", "gone.txt"].map(|name| h.scratch.0.join(name)).to_vec();
    h.portal.offer(paths[..1].to_vec());
    assert_eq!(turn().await, before, "nothing changed");
    h.portal.offer(paths);
    assert_ne!(turn().await, before);
    let second = list().await;
    assert!(second.starts_with(&first) && second.lines().count() == 2, "a.txt keeps its address");
    h.portal.offer(Vec::new());
    assert!(list().await.is_empty());
    let id = first.split(' ').next().unwrap();
    assert_eq!(h.send("GET", &format!("/api/files/{id}"), &cookies, b"").await.status, 404);
}
