//! Exponential backoff in a bounded least-recently-used table.
//!
//! Before authentication key it by [`SourceKey`]; after `IK` message 1, by the
//! peer's static key.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

/// Entries kept. A new key evicts the least recently used one.
pub const BACKOFF_CAPACITY: usize = 256;
const MAX_DELAY_SECS: u64 = 300;
/// An entry is forgotten once its delay has been over for this long.
const DECAY: Duration = Duration::from_secs(2 * MAX_DELAY_SECS);

/// A source address as one backoff bucket. Global IPv6 counts per `/64`.
/// Link-local IPv6 counts per interface and address: every link shares
/// `fe80::/64`, so one bucket would let a LAN peer lock out USB and Wi-Fi Direct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKey {
    V4(Ipv4Addr),
    V6Prefix(u64),
    V6LinkLocal { scope_id: u32, addr: Ipv6Addr },
}

/// Takes a socket address, because only it carries the IPv6 scope.
impl From<SocketAddr> for SourceKey {
    fn from(source: SocketAddr) -> Self {
        let scope_id = match source {
            SocketAddr::V6(v6) => v6.scope_id(),
            SocketAddr::V4(_) => 0,
        };
        // Unmap first, or every mapped IPv4 client would share one /64.
        match source.ip().to_canonical() {
            IpAddr::V4(v4) => Self::V4(v4),
            IpAddr::V6(addr) if addr.is_unicast_link_local() => {
                Self::V6LinkLocal { scope_id, addr }
            }
            IpAddr::V6(v6) => Self::V6Prefix((u128::from(v6) >> 64) as u64),
        }
    }
}

struct Entry<K> {
    key: K,
    failures: u32,
    until: Instant,
}

/// Delays of 1, 2, 4 ... 300 s per key.
pub struct Backoff<K>(VecDeque<Entry<K>>);

impl<K> Default for Backoff<K> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<K: PartialEq> Backoff<K> {
    /// Removes the entry so the caller can re-insert it as most recent.
    fn take(&mut self, key: &K) -> Option<Entry<K>> {
        let index = self.0.iter().position(|e| e.key == *key)?;
        self.0.remove(index)
    }

    fn decay(&mut self, now: Instant) {
        self.0
            .retain(|e| now.saturating_duration_since(e.until) < DECAY);
    }

    /// `Err` holds the time still to wait.
    pub fn check(&mut self, key: &K, now: Instant) -> Result<(), Duration> {
        self.decay(now);
        let Some(entry) = self.take(key) else {
            return Ok(());
        };
        let wait = entry.until.saturating_duration_since(now);
        self.0.push_back(entry);
        if wait.is_zero() { Ok(()) } else { Err(wait) }
    }

    /// Returns the new delay.
    pub fn record_failure(&mut self, key: K, now: Instant) -> Duration {
        self.decay(now);
        let failures = self.take(&key).map_or(0, |e| e.failures).saturating_add(1);
        let secs = 1u64
            .checked_shl(failures - 1)
            .map_or(MAX_DELAY_SECS, |s| s.min(MAX_DELAY_SECS));
        let delay = Duration::from_secs(secs);
        if self.0.len() >= BACKOFF_CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(Entry {
            key,
            failures,
            until: now + delay,
        });
        delay
    }

    pub fn record_success(&mut self, key: &K) {
        self.take(key);
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
