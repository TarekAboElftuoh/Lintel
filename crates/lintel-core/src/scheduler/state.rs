//! Whether a link is healthy, silent (SUSPECT) or gone. A silent link gets no
//! work and its bytes may be copied elsewhere, but it stays open: a weak radio
//! is often quiet for a second and then goes on (protocol §8.6).

use lintel_proto::TransportChannel;

use super::Scheduler;
use super::lane::{Lane, SECOND};
use crate::session::LinkId;

const MS: u64 = 1_000_000;
/// Silence with bytes in flight that makes a fast link SUSPECT. The peer's own
/// writer is never quiet longer than 250 ms, or 100 ms while bytes move.
const SILENT_BUSY: u64 = 300 * MS;
/// The same with nothing in flight: only control waits, so there is less hurry.
const SILENT_IDLE: u64 = 600 * MS;
/// RFCOMM peers send at least every second.
const SILENT_RFCOMM: u64 = 2_500 * MS;
/// Shortest silence that closes a link. TCP needs up to three seconds to go on
/// after a radio was away for half of that.
const DEAD: u64 = 5 * SECOND;
/// Round trips closer together than this do not decide where control goes.
const RTT_STEP: u64 = 50 * MS;

impl Lane {
    pub fn is_rfcomm(&self) -> bool {
        self.kind == TransportChannel::BluetoothRfcomm
    }

    /// Uses the best round trip: the smoothed one includes our own queue, and
    /// a link that still delivers is not silent however long that queue is.
    fn silent(&self, now: u64) -> bool {
        let quiet = now.saturating_sub(self.last_rx);
        let cadence = self.peer_cadence_ns.unwrap_or(0);
        if self.is_rfcomm() {
            return quiet > SILENT_RFCOMM.max(cadence.saturating_mul(2).saturating_add(500 * MS));
        }
        let rtt = if self.min_rtt == u64::MAX {
            0
        } else {
            self.min_rtt
        };
        let idle_limit = SILENT_IDLE
            .max(3 * rtt)
            .max(cadence.saturating_mul(2).saturating_add(100 * MS));
        let busy = now.saturating_sub(self.last_rx.max(self.busy_from));
        (!self.inflight.is_empty() && busy > SILENT_BUSY.max(2 * rtt)) || quiet > idle_limit
    }

    /// `max(5 s, 4 x RTT, 4 x one record, 4 x peer cadence)`.
    fn timeout_ns(&self) -> u64 {
        let record = self.kind.max_plaintext() as f64 / self.rate.max(1.0);
        let cadence = self.peer_cadence_ns.unwrap_or(0).saturating_mul(4);
        DEAD.max(4 * self.srtt)
            .max((4.0 * record * SECOND as f64) as u64)
            .max(cadence)
    }
}

impl Scheduler {
    /// Records the peer's declared `CADENCE` silence ceiling for `link`.
    pub fn set_cadence(&mut self, link: LinkId, max_silence_ms: u32) {
        if let Some(lane) = self.lanes.get_mut(&link) {
            lane.peer_cadence_ns = Some(u64::from(max_silence_ms) * MS);
        }
    }
    /// An authenticated record arrived: the link is alive. True if it had been
    /// silent.
    pub fn heard(&mut self, link: LinkId, now: u64) -> bool {
        let Some(lane) = self.lanes.get_mut(&link) else {
            return false;
        };
        lane.last_rx = now;
        let back = std::mem::take(&mut lane.suspect);
        if back {
            // A stall costs half the window, once. An idle link that was late
            // to say so (a phone asleep) keeps it.
            if !lane.inflight.is_empty() {
                lane.congestion.back_off();
            }
            lane.trust_from = now;
            lane.restart_window(now);
        }
        back
    }

    /// Marks links that went silent; true if there are new ones. `unread`
    /// links have records waiting for us, so the silence is ours.
    pub fn mark_silent(&mut self, now: u64, unread: impl Fn(LinkId) -> bool) -> bool {
        let mut new = false;
        for (&id, lane) in &mut self.lanes {
            if !lane.suspect && lane.silent(now) && !unread(id) {
                lane.suspect = true;
                new = true;
            }
        }
        new
    }

    pub fn is_suspect(&self, link: LinkId) -> bool {
        self.lanes.get(&link).is_some_and(|l| l.suspect)
    }

    pub fn any_suspect(&self) -> bool {
        self.lanes.values().any(|l| l.suspect)
    }

    pub fn any_healthy(&self) -> bool {
        self.lanes.values().any(|l| !l.suspect)
    }

    pub(super) fn fast_link_up(&self) -> bool {
        self.lanes.values().any(|l| !l.suspect && !l.is_rfcomm())
    }

    /// Order in which links are used for control: the lowest first.
    pub fn rank(&self, link: LinkId) -> (bool, bool, bool, u64) {
        self.lanes
            .get(&link)
            .map_or((true, true, true, u64::MAX), |l| {
                let new = l.congestion.on_probation();
                (l.suspect, l.is_rfcomm(), new, l.srtt / RTT_STEP)
            })
    }

    /// Links that have been silent past their dead-channel timeout.
    pub fn dead(&self, now: u64) -> Vec<LinkId> {
        let dead = |(_, l): &(&LinkId, &Lane)| now.saturating_sub(l.last_rx) > l.timeout_ns();
        self.lanes.iter().filter(dead).map(|(id, _)| *id).collect()
    }
}
