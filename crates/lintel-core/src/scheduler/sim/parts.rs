//! What a simulated run is made of, and what it reports.

use lintel_proto::TransportChannel;

use crate::session::LinkId;

/// A stalled link loses nothing and goes on later, like TCP; one that ended
/// says nothing about it.
#[derive(Clone)]
pub struct Link {
    pub kind: TransportChannel,
    pub rate: u64,
    pub delay: u64,
    pub joins: u64,
    /// `(from, to)`, in order.
    pub stalls: Vec<(u64, u64)>,
    pub ends: u64,
    /// From here on our data is swallowed while the peer's keepalives still
    /// arrive: a radio that receives but cannot send, or a peer that only pings.
    pub mute: u64,
}

impl Link {
    pub fn new(kind: TransportChannel, rate: u64, delay: u64) -> Self {
        let (joins, stalls, ends, mute) = (0, Vec::new(), u64::MAX, u64::MAX);
        Self {
            kind,
            rate,
            delay,
            joins,
            stalls,
            ends,
            mute,
        }
    }

    /// When something due at `t` really happens.
    pub fn moves(&self, mut t: u64) -> Option<u64> {
        for &(from, to) in &self.stalls {
            if (from..to).contains(&t) {
                t = to;
            }
        }
        (t < self.ends).then_some(t)
    }
}

#[derive(Default)]
pub struct Report {
    pub took: u64,
    /// `(time, new bytes)` as the sender learns of them.
    pub progress: Vec<(u64, u64)>,
    pub closed: Vec<LinkId>,
    /// Bytes that arrived though the receiver had them.
    pub twice: u64,
    /// File bytes each link was first to be acknowledged for.
    pub delivered: Vec<u64>,
}

impl Report {
    /// Longest time without progress that ends after `from`.
    pub fn gap(&self, from: u64) -> u64 {
        let times = self.progress.iter().map(|p| p.0);
        let gaps = times.clone().skip(1).zip(times);
        let after = gaps.filter(|(next, _)| *next > from);
        after.map(|(next, last)| next - last).max().unwrap_or(0)
    }
}
