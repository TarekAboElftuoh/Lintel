use std::net::{IpAddr, SocketAddr, SocketAddrV6};
use std::time::{Duration, Instant};

use lintel_crypto::backoff::BACKOFF_CAPACITY;
use lintel_crypto::{Backoff, PairingMode, SourceKey};

fn key(text: &str) -> SourceKey {
    SourceKey::from(SocketAddr::new(text.parse::<IpAddr>().unwrap(), 1))
}

fn scoped(text: &str, scope_id: u32) -> SourceKey {
    let address = SocketAddrV6::new(text.parse().unwrap(), 1, 0, scope_id);
    SourceKey::from(SocketAddr::V6(address))
}

#[test]
fn link_local_counts_per_interface_and_address() {
    let now = Instant::now();
    let mut backoff = Backoff::default();
    backoff.record_failure(scoped("fe80::bad", 4), now);
    assert!(backoff.check(&scoped("fe80::bad", 4), now).is_err());
    for other in [scoped("fe80::1", 4), scoped("fe80::bad", 9)] {
        assert_eq!(backoff.check(&other, now), Ok(()));
    }
}

#[test]
fn an_idle_penalty_is_forgotten() {
    let now = Instant::now();
    let mut backoff = Backoff::default();
    for _ in 0..12 {
        backoff.record_failure(1, now);
    }
    // Still remembered shortly after the 300 s delay ends.
    let soon = now + Duration::from_secs(301);
    assert_eq!(backoff.record_failure(1, soon).as_secs(), 300);
    let idle = soon + Duration::from_secs(900);
    assert_eq!(backoff.check(&1, idle), Ok(()));
    assert!(backoff.is_empty());
    assert_eq!(backoff.record_failure(1, idle).as_secs(), 1);
}

#[test]
fn ipv6_counts_per_slash_64_and_mapped_ipv4_stays_separate() {
    assert_eq!(key("2001:db8:1:2::1"), key("2001:db8:1:2:ffff::9"));
    assert_ne!(key("2001:db8:1:2::1"), key("2001:db8:1:3::1"));
    assert_eq!(key("::ffff:192.168.1.5"), key("192.168.1.5"));
    assert_ne!(key("::ffff:192.168.1.5"), key("::ffff:192.168.1.6"));
}

#[test]
fn delay_doubles_to_300_seconds() {
    let now = Instant::now();
    let mut backoff = Backoff::default();
    let delays: Vec<_> = (0..11)
        .map(|_| backoff.record_failure(key("10.0.0.1"), now).as_secs())
        .collect();
    assert_eq!(delays, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
    for _ in 0..100 {
        backoff.record_failure(key("10.0.0.1"), now);
    }
    let wait = backoff.check(&key("10.0.0.1"), now);
    assert_eq!(wait, Err(Duration::from_secs(300)));
    let later = now + Duration::from_secs(300);
    assert_eq!(backoff.check(&key("10.0.0.1"), later), Ok(()));
    backoff.record_success(&key("10.0.0.1"));
    assert!(backoff.is_empty());
}

#[test]
fn the_table_is_bounded_and_evicts_the_least_recent() {
    let now = Instant::now();
    let mut backoff = Backoff::default();
    for i in 0..BACKOFF_CAPACITY as u32 {
        backoff.record_failure(i, now);
    }
    // Touch the oldest so the second oldest goes instead.
    assert!(backoff.check(&0, now).is_err());
    backoff.record_failure(9999, now);
    assert_eq!(backoff.len(), BACKOFF_CAPACITY);
    assert!(backoff.check(&0, now).is_err());
    assert!(backoff.check(&1, now).is_ok());
}

#[test]
fn ten_failures_an_hour_close_pairing_after_every_reopen() {
    let now = Instant::now();
    let mut mode = PairingMode::default();
    for i in 0..10 {
        if i % 2 == 0 {
            mode.open(now).unwrap();
        }
        mode.record_failure(now);
    }
    assert!(!mode.is_open());
    assert!(mode.open(now).is_err());
    let next_hour = now + Duration::from_secs(3601);
    mode.open(next_hour).unwrap();
    mode.record_failure(next_hour);
    assert!(mode.is_open());
}
