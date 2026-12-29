//! Token burn, cookie checks, expiry, backoff and the approval gate.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use super::{harness, harness_with};
use crate::auth::{Approval, Auth, HARD_CAP, IDLE_TIMEOUT, Refused, hex, random_secret};

fn peer(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn auth(now: Instant) -> (Auth, String) {
    let token = random_secret().unwrap();
    let text = hex(token.expose()).to_string();
    (Auth::new(token, now), text)
}

#[test]
fn token_is_single_use_and_wrong_guesses_back_off() {
    let now = Instant::now();
    let (auth, token) = auth(now);
    let lan = peer("192.168.1.9:5000");
    let wrong = "0".repeat(64);
    assert_eq!(
        auth.exchange(lan, wrong.as_bytes(), now),
        Err(Refused::Unauthorized)
    );
    let wait = Refused::Backoff(Duration::from_secs(1));
    assert_eq!(auth.exchange(lan, token.as_bytes(), now), Err(wait));
    // Another address is not blocked, and a wrong guess did not burn it.
    let other = peer("192.168.1.10:5000");
    assert!(auth.exchange(other, token.as_bytes(), now).is_ok());
    let again = auth.exchange(peer("192.168.1.11:1"), token.as_bytes(), now);
    assert_eq!(again, Err(Refused::Unauthorized));
}

#[test]
fn sessions_bind_to_the_address_and_expire() {
    let start = Instant::now();
    let (auth, token) = auth(start);
    let lan = peer("192.168.1.9:5000");
    let cookie = auth.exchange(lan, token.as_bytes(), start).unwrap();
    let check = |from, at| auth.check(from, Some(&cookie), at, true);
    assert_eq!(check(lan, start), Ok(Approval::Pending));
    auth.decide(true, start);
    auth.decide(false, start);
    assert_eq!(check(lan, start), Ok(Approval::Approved));
    assert!(check(peer("192.168.1.10:5000"), start).is_err());
    let mut at = start;
    while at + IDLE_TIMEOUT / 2 < start + HARD_CAP {
        at += IDLE_TIMEOUT / 2;
        assert_eq!(check(lan, at), Ok(Approval::Approved));
    }
    assert!(check(lan, start + HARD_CAP).is_err());
}

#[test]
fn idle_sessions_and_unused_tokens_expire() {
    let start = Instant::now();
    let (auth_a, token) = auth(start);
    let lan = peer("192.168.1.9:5000");
    let cookie = auth_a.exchange(lan, token.as_bytes(), start).unwrap();
    auth_a.decide(true, start);
    // Status polling (`touch == false`) does not keep the session alive.
    let half = start + IDLE_TIMEOUT / 2;
    assert!(auth_a.check(lan, Some(&cookie), half, false).is_ok());
    let idle = start + IDLE_TIMEOUT;
    assert!(auth_a.check(lan, Some(&cookie), idle, false).is_err());

    let (auth_b, token) = auth(start);
    assert!(auth_b.exchange(lan, token.as_bytes(), idle).is_err());
}

#[test]
fn close_wipes_the_session() {
    let now = Instant::now();
    let (auth, token) = auth(now);
    let lan = peer("192.168.1.9:5000");
    let cookie = auth.exchange(lan, token.as_bytes(), now).unwrap();
    auth.close();
    assert!(auth.check(lan, Some(&cookie), now, true).is_err());
}

#[tokio::test]
async fn cookie_is_locked_down_and_token_burns() {
    let h = harness(true);
    let token = h.token();
    let first = h.send("POST", "/api/auth", &[], token.as_bytes()).await;
    let cookie = first.header("set-cookie").unwrap();
    for flag in [
        "__Host-lintel=",
        "Secure",
        "HttpOnly",
        "SameSite=Strict",
        "Path=/",
    ] {
        assert!(cookie.contains(flag), "{flag}");
    }
    assert!(!cookie.contains(&token));
    let second = h.send("POST", "/api/auth", &[], token.as_bytes()).await;
    assert_eq!(second.status, 401);
    assert!(second.header("set-cookie").is_none());
}

#[tokio::test]
async fn racing_exchanges_yield_one_session() {
    let h = harness(true);
    let token = h.token();
    let (a, b) = tokio::join!(
        h.send("POST", "/api/auth", &[], token.as_bytes()),
        h.send("POST", "/api/auth", &[], token.as_bytes()),
    );
    let ok = [a.status, b.status].iter().filter(|&&s| s == 200).count();
    assert_eq!(ok, 1);
}

async fn assert_locked(h: &super::Harness, cookie: &str) {
    let cookies = [("Cookie", cookie)];
    assert_eq!(h.send("GET", "/api/files", &cookies, b"").await.status, 403);
    assert_eq!(
        h.send("GET", "/api/files/x", &cookies, b"").await.status,
        403
    );
    assert_eq!(h.upload(cookie, "a.txt", 0, 1, b"a").await.status, 403);
    assert!(h.scratch.listing().is_empty());
}

#[tokio::test]
async fn unapproved_browsers_get_nothing() {
    let pending = harness_with(true, Duration::from_millis(1500), |_, _| {});
    let cookie = pending.sign_in().await;
    assert_locked(&pending, &cookie).await;

    let denied = harness(false);
    let (cookie, state) = denied.settled().await;
    assert_eq!(state, "denied");
    assert_locked(&denied, &cookie).await;

    let silent = harness_with(true, Duration::from_millis(400), |config, _| {
        config.approval_timeout = Duration::from_millis(50);
    });
    let (cookie, state) = silent.settled().await;
    assert_eq!(state, "denied");
    assert_locked(&silent, &cookie).await;
}

#[tokio::test]
async fn no_cookie_or_a_forged_one_is_unauthorized() {
    let h = harness(true);
    h.settled().await;
    assert_eq!(h.send("GET", "/api/files", &[], b"").await.status, 401);
    let forged = format!("__Host-lintel={}", "ab".repeat(32));
    let cookies = [("Cookie", forged.as_str())];
    assert_eq!(h.send("GET", "/api/files", &cookies, b"").await.status, 401);
    // The failure now backs this address off.
    assert_eq!(h.send("GET", "/api/files", &cookies, b"").await.status, 429);
}

#[test]
fn transfers_stop_at_the_hard_cap_and_on_close() {
    let start = Instant::now();
    let (auth, token) = auth(start);
    let lan = peer("192.168.1.9:5000");
    auth.exchange(lan, token.as_bytes(), start).unwrap();
    auth.decide(true, start);
    let mut at = start;
    while at + IDLE_TIMEOUT / 2 < start + HARD_CAP {
        at += IDLE_TIMEOUT / 2;
        assert!(auth.keep_alive(at));
    }
    assert!(!auth.keep_alive(start + HARD_CAP));
    auth.close();
    assert!(!auth.keep_alive(at));
}
