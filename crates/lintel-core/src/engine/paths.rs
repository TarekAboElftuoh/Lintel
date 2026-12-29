//! In-band encrypted address advertisement (`PATHS`) state and rate limiting.
//!
//! At most 4 `PATHS` frames per second are accepted from a peer; excess is a
//! protocol violation (`ERROR(12)`). Older sequence numbers are ignored.

use std::collections::VecDeque;

use crate::error::CoreError;
use crate::wire::{Body, MAX_PATHS, Message, PeerPath};

const SECOND_NS: u64 = 1_000_000_000;
const MAX_RX_PER_SEC: usize = 4;

#[derive(Default)]
pub(super) struct PathsState {
    local: Vec<PeerPath>,
    local_seq: u32,
    remote_seq: Option<u32>,
    rx_times: VecDeque<u64>,
}

impl PathsState {
    /// Replaces our advertised paths. Returns a `PATHS` frame when they changed.
    pub fn update_local(&mut self, paths: Vec<PeerPath>) -> Option<Message> {
        let mut clean = Vec::new();
        for p in paths {
            if p.is_valid() && !clean.contains(&p) {
                clean.push(p);
                if clean.len() == MAX_PATHS {
                    break;
                }
            }
        }
        if self.local_seq > 0 && clean == self.local {
            return None;
        }
        self.local = clean;
        self.local_seq = self.local_seq.saturating_add(1).max(1);
        self.current()
    }

    /// Current advertisement to send to a newly connected `CAP_PATHS` lane.
    pub fn current(&self) -> Option<Message> {
        (self.local_seq > 0).then(|| {
            Message::bare(Body::Paths {
                seq: self.local_seq,
                paths: self.local.clone(),
            })
        })
    }

    /// Clears remote sequence tracking when the peer starts a fresh `group_id`.
    pub fn reset_remote(&mut self) {
        self.remote_seq = None;
    }

    /// Validates rate limit and monotonicity for an incoming `PATHS` frame.
    /// Returns `Ok(None)` when `seq` is stale, `Ok(Some(paths))` when newer,
    /// and `Err(CoreError::Violation)` if the peer exceeded 4 frames/s.
    pub fn on_remote(
        &mut self,
        seq: u32,
        paths: Vec<PeerPath>,
        now: u64,
    ) -> Result<Option<Vec<PeerPath>>, CoreError> {
        while let Some(&t) = self.rx_times.front() {
            if now.saturating_sub(t) >= SECOND_NS {
                self.rx_times.pop_front();
            } else {
                break;
            }
        }
        if self.rx_times.len() >= MAX_RX_PER_SEC {
            return Err(CoreError::Violation("paths rate limit"));
        }
        self.rx_times.push_back(now);
        if paths.len() > MAX_PATHS || paths.iter().any(|p| !p.is_valid()) {
            return Err(CoreError::Violation("invalid peer path"));
        }
        if self.remote_seq.is_some_and(|prev| seq <= prev) {
            return Ok(None);
        }
        self.remote_seq = Some(seq);
        Ok(Some(paths))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lintel_proto::TransportChannel::WifiLan;

    fn path(ip: &str, prefix: u8) -> PeerPath {
        PeerPath { channel: WifiLan, ip: ip.parse().unwrap(), prefix, port: 49000 }
    }

    #[test]
    fn update_local_and_on_remote_reject_non_local_unicast() {
        let mut state = PathsState::default();
        let good = path("192.168.1.5", 24);
        let msg = state
            .update_local(vec![path("127.0.0.1", 8), path("::1", 128), path("8.8.8.8", 24), good])
            .expect("valid path emitted");
        assert!(matches!(msg.body, Body::Paths { paths, .. } if paths == vec![good]));

        for (ip, prefix) in [
            ("8.8.8.8", 24), ("::ffff:8.8.8.8", 128), ("127.0.0.1", 8), ("::1", 128),
            ("::ffff:127.0.0.1", 128), ("0.0.0.0", 8), ("::", 128), ("224.0.0.1", 24),
            ("ff02::1", 64), ("255.255.255.255", 32), ("100.64.0.1", 10), ("fd7a:115c:a1e0::1", 64),
        ] {
            let mut s = PathsState::default();
            assert!(s.on_remote(1, vec![path(ip, prefix)], 1).is_err(), "{ip}");
        }
    }
}
