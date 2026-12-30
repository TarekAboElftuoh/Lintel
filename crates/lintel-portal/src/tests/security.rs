//! Security regression tests for P1-1..P1-4, P2-1..P2-3, and Row G assets.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{Gate, LOOPBACK, Scratch, harness, harness_with};
use crate::auth::{Approval, Auth, HARD_CAP, IDLE_TIMEOUT, Refused, hex, random_secret};
use crate::conn::{MAX_PREAUTH_PER_IP, MAX_PREAUTH_TOTAL, RESERVED_SESSION_SLOTS, SlotPool, TimedIo};
use crate::{Portal, PortalConfig};

fn peer(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn new_auth(now: Instant) -> (Auth, String) {
    let token = random_secret().unwrap();
    let text = hex(token.expose()).to_string();
    (Auth::new(token, now), text)
}

#[test]
fn p1_1_slot_pool_isolates_approved_session_from_preauth_flood() {
    let pool = SlotPool::new();
    let mut held = Vec::new();
    for host in 1..=4u8 {
        let p = peer(&format!("192.168.1.{host}:5000"));
        for _ in 0..MAX_PREAUTH_PER_IP {
            held.push(pool.try_acquire(p, false).unwrap());
        }
        assert!(pool.try_acquire(p, false).is_none());
    }
    assert_eq!(held.len(), MAX_PREAUTH_TOTAL);
    // Global pre-auth slots are full, yet the approved IP still gets all reserved slots.
    let approved = peer("192.168.1.99:5000");
    let mut session = Vec::new();
    for _ in 0..RESERVED_SESSION_SLOTS {
        session.push(pool.try_acquire(approved, true).unwrap());
    }
    assert!(pool.try_acquire(approved, true).is_none());
    drop(held);
    drop(session);
}

#[tokio::test]
async fn p1_1_timed_io_enforces_idle_and_write_stall_timeouts() {
    let (mut client, server) = tokio::io::duplex(16);
    let mut timed = TimedIo::new(server, Duration::from_millis(60), Duration::from_millis(60));
    let mut buf = [0u8; 8];
    let err = timed.read(&mut buf).await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);

    // Fill the duplex buffer and stall the reader to trigger write-stall timeout.
    let payload = [42u8; 64];
    let write_err = timed.write_all(&payload).await.unwrap_err();
    assert_eq!(write_err.kind(), std::io::ErrorKind::TimedOut);
    let _ = client.shutdown().await;
}

#[tokio::test]
async fn p1_1_approved_session_has_reserved_slots() {
    let h = harness(true);
    let (_cookie, state) = h.settled().await;
    assert_eq!(state, "approved");
    let mut held = Vec::new();
    for _ in 0..RESERVED_SESSION_SLOTS {
        held.push(h.connect(&rustls::version::TLS13).await.unwrap());
    }
    assert!(h.connect(&rustls::version::TLS13).await.is_err());
    drop(held);
}

#[cfg(windows)]
#[tokio::test]
async fn p1_2_uploaded_file_has_mark_of_the_web() {
    let h = harness(true);
    let (cookie, state) = h.settled().await;
    assert_eq!(state, "approved");
    assert_eq!(h.upload(&cookie, "motw.txt", 0, 5, b"hello").await.status, 201);
    let mut ads = h.scratch.inbox().join("motw.txt").into_os_string();
    ads.push(":Zone.Identifier");
    let content = std::fs::read_to_string(&ads).unwrap();
    assert_eq!(content, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[tokio::test]
async fn p1_3_no_placeholder_and_abort_never_deletes_user_dest() {
    let h = harness(true);
    let (cookie, _) = h.settled().await;
    // First chunk leaves only a `.lintel-*.part` file, never `dest`.
    assert_eq!(h.upload(&cookie, "keep.txt", 0, 6, b"abc").await.status, 202);
    let dest = h.scratch.inbox().join("keep.txt");
    assert!(!dest.exists());
    // Local user writes `keep.txt` while the upload is paused.
    std::fs::write(&dest, b"user-data").unwrap();
    // Finalizing takes the next free name and preserves `user-data`.
    assert_eq!(h.upload(&cookie, "keep.txt", 3, 6, b"def").await.status, 201);
    assert_eq!(std::fs::read(h.scratch.inbox().join("keep (2).txt")).unwrap(), b"abcdef");
    assert_eq!(std::fs::read(&dest).unwrap(), b"user-data");
    // Starting another upload (which drops any partial) must also preserve `user-data`.
    assert_eq!(h.upload(&cookie, "other.txt", 0, 2, b"ok").await.status, 201);
    assert_eq!(std::fs::read(&dest).unwrap(), b"user-data");
}

#[test]
fn p1_3_inbox_must_be_a_regular_directory() {
    let scratch = Scratch::new();
    let not_a_dir = scratch.0.join("plain-file");
    std::fs::write(&not_a_dir, b"x").unwrap();
    let config = PortalConfig::new(LOOPBACK, not_a_dir);
    let gate = Arc::new(Gate {
        allow: true,
        delay: Duration::ZERO,
    });
    assert!(Portal::start_on(config, gate).is_err());
}

#[test]
fn p1_4_ipv6_ula_backoff_cannot_lock_out_approved_session() {
    let now = Instant::now();
    let (auth, token) = new_auth(now);
    let phone = peer("[fd00:abcd::10]:5000");
    let attacker = peer("[fd00:abcd::dead]:6000");
    let cookie = auth.exchange(phone, token.as_bytes(), now).unwrap();
    auth.decide(true, now);

    // Attacker on the same /64 sends forged cookies to trigger /64 backoff.
    let forged = "ab".repeat(32);
    assert_eq!(
        auth.check(attacker, Some(&forged), now, true),
        Err(Refused::Unauthorized)
    );
    assert!(matches!(
        auth.check(attacker, Some(&forged), now, true),
        Err(Refused::Backoff(_))
    ));
    // The approved browser on the same /64 is unaffected.
    assert_eq!(
        auth.check(phone, Some(&cookie), now, true),
        Ok(Approval::Approved)
    );
}

#[test]
fn p2_1_and_p2_2_decide_and_keep_alive_enforce_expiry_and_approval() {
    let start = Instant::now();
    let (auth, token) = new_auth(start);
    let lan = peer("192.168.1.9:5000");
    let cookie = auth.exchange(lan, token.as_bytes(), start).unwrap();
    // Unapproved pending session cannot use keep_alive or remaining_hard_cap.
    assert!(!auth.keep_alive(start));
    assert!(auth.remaining_hard_cap(start).is_none());
    assert!(auth.approved_ip(start).is_none());
    // Idle-expired pending session cannot be revived by a late decide(true).
    let expired = start + IDLE_TIMEOUT;
    auth.decide(true, expired);
    assert!(auth.approved_ip(expired).is_none());
    assert_eq!(
        auth.check(lan, Some(&cookie), expired, true),
        Err(Refused::Unauthorized)
    );

    // Approved session reports remaining_hard_cap until HARD_CAP.
    let (auth2, token2) = new_auth(start);
    auth2.exchange(lan, token2.as_bytes(), start).unwrap();
    auth2.decide(true, start);
    assert!(auth2.remaining_hard_cap(start).is_some());
    assert!(auth2.remaining_hard_cap(start + HARD_CAP).is_none());
}

#[tokio::test]
async fn p2_2_removed_offer_returns_404_and_row_g_assets_pass_hygiene() {
    let h = harness_with(true, Duration::ZERO, |config, scratch| {
        let offered = scratch.0.join("vanish.txt");
        std::fs::write(&offered, b"bye").unwrap();
        config.offered = vec![offered];
    });
    let (cookie, _) = h.settled().await;
    let cookies = [("Cookie", cookie.as_str())];
    let list = h.send("GET", "/api/files", &cookies, b"").await.text();
    let id = list.split_whitespace().next().unwrap();
    std::fs::remove_file(h.scratch.0.join("vanish.txt")).unwrap();
    let reply = h.send("GET", &format!("/api/files/{id}"), &cookies, b"").await;
    assert_eq!(reply.status, 404);

    // P2-3 & Row G asset checks.
    let js = h.send("GET", "/app.js", &[], b"").await.text();
    assert!(js.contains("token = \"\""));
    assert!(js.contains("if (!reply.ok)"));
    assert!(js.contains("waitForApproval().catch(lost)"));
}
