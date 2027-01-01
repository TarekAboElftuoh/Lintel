//! Whether a link is healthy, silent (SUSPECT) or gone. A silent link gets no
//! work and its bytes may be copied elsewhere, but it stays open: a weak radio
//! is often quiet for a second and then goes on (protocol §8.6).

use lintel_proto::TransportChannel;

use super::Scheduler;
use super::lane::{Lane, SECOND};
use crate::pacer::UNIT;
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
/// Longest a measured fast link may go without confirming a whole span.
const STALL_MAX: u64 = 2 * SECOND;
/// Longest any timeout grows, whatever a peer makes us measure. A link that
/// confirms nothing for this long is closed even though it still talks.
const MAX_TIMEOUT: u64 = 30 * SECOND;
/// A browser on a phone is frozen while another app is shown, and goes on where it was.
/// The page waits as long (`AWAY_MS`).
const AWAY: u64 = 300 * SECOND;
/// Longest silence ceiling a peer's `CADENCE` may ask for.
const MAX_CADENCE_MS: u32 = 5_000;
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
        if self.unanswered().is_some_and(|due| now > due) {
            return true;
        }
        if self.is_rfcomm() {
            return quiet > self.quiet_limit();
        }
        let rtt = self.best_rtt();
        let busy = now.saturating_sub(self.last_rx.max(self.busy_from));
        let silent_busy = SILENT_BUSY.max(rtt.saturating_mul(2));
        (!self.inflight.is_empty() && busy > silent_busy) || quiet > self.quiet_limit()
    }

    /// Longest quiet with nothing asked of the link.
    fn quiet_limit(&self) -> u64 {
        let cadence = self.peer_cadence_ns.unwrap_or(0).saturating_mul(2);
        if self.is_rfcomm() {
            return SILENT_RFCOMM.max(cadence.saturating_add(500 * MS));
        }
        SILENT_IDLE
            .max(self.best_rtt().saturating_mul(3))
            .max(cadence.saturating_add(100 * MS))
    }

    /// When a probe that nothing has answered makes the link silent.
    fn unanswered(&self) -> Option<u64> {
        let limit = if self.is_rfcomm() {
            SILENT_RFCOMM
        } else {
            SILENT_IDLE.max(self.best_rtt().saturating_mul(3))
        };
        let asked = self.asked_at.filter(|&at| self.last_rx <= at)?;
        Some(asked.saturating_add(limit))
    }

    /// Zero until there is one.
    fn best_rtt(&self) -> u64 {
        if self.min_rtt == u64::MAX {
            0
        } else {
            self.min_rtt.min(SECOND)
        }
    }

    /// Bytes are in flight and none has been confirmed for too long, however
    /// much else arrives. Unlike silence this survives a peer that only pings,
    /// and a radio that receives but cannot send.
    fn stalled(&self, now: u64) -> bool {
        let limit = if self.is_rfcomm() {
            SILENT_RFCOMM
        } else if !self.measured {
            // The prior rate says nothing about a weak link.
            SECOND.max(self.best_rtt().saturating_mul(2))
        } else {
            let units = (4 * UNIT) as f64 / self.rate.max(1.0);
            let needs = self.best_rtt().saturating_mul(2);
            let needs = needs.saturating_add((units * SECOND as f64) as u64);
            SILENT_BUSY.max(needs).min(STALL_MAX)
        };
        !self.inflight.is_empty() && now.saturating_sub(self.progress_at) > limit
    }

    /// `max(5 s, 4 x RTT, 4 x one record, 4 x peer cadence)`, at most 30 s. A browser gets longer.
    fn timeout_ns(&self) -> u64 {
        if self.kind == TransportChannel::WebRtc {
            return AWAY;
        }
        let record = self.kind.max_plaintext() as f64 / self.rate.max(1.0);
        let cadence = self.peer_cadence_ns.unwrap_or(0).saturating_mul(4);
        DEAD.max(self.srtt.saturating_mul(4))
            .max((4.0 * record * SECOND as f64) as u64)
            .max(cadence)
            .min(MAX_TIMEOUT)
    }
}

impl Scheduler {
    /// Records the peer's declared `CADENCE` silence ceiling for `link`.
    pub fn set_cadence(&mut self, link: LinkId, max_silence_ms: u32) {
        if let Some(lane) = self.lanes.get_mut(&link) {
            let ms = max_silence_ms.min(MAX_CADENCE_MS);
            lane.peer_cadence_ns = Some(u64::from(ms) * MS);
        }
    }
    /// Work is starting: a peer resting at a slow `CADENCE` must answer soon,
    /// or its long quiet would hide a link that died meanwhile.
    pub fn probe(&mut self, now: u64) {
        for lane in self.lanes.values_mut() {
            if lane.peer_cadence_ns.is_some_and(|c| c > SECOND) && lane.unanswered().is_none() {
                lane.asked_at = Some(now);
            }
        }
    }

    /// The earliest moment a link could count as silent or dead.
    pub fn next_due(&self) -> Option<u64> {
        let due = |l: &Lane| {
            let dead = l.last_rx.saturating_add(l.timeout_ns());
            if l.suspect {
                return dead;
            }
            let silent = l.last_rx.saturating_add(l.quiet_limit());
            dead.min(silent).min(l.unanswered().unwrap_or(u64::MAX))
        };
        self.lanes.values().map(due).min()
    }
    /// An authenticated record arrived: the link is alive. True if that ended a
    /// SUSPECT spell; a stalled link stays one until it confirms bytes.
    pub fn heard(&mut self, link: LinkId, now: u64) -> bool {
        let Some(lane) = self.lanes.get_mut(&link) else {
            return false;
        };
        lane.last_rx = now;
        let back = lane.suspect && !lane.stalled(now);
        if back {
            lane.recover(now);
        }
        back
    }

    /// Marks links that went silent or stalled; true if there are new ones. `unread`
    /// links have records waiting for us, so the silence is ours.
    pub fn mark_silent(&mut self, now: u64, unread: impl Fn(LinkId) -> bool) -> bool {
        let mut new = false;
        for (&id, lane) in &mut self.lanes {
            if !lane.suspect && (lane.silent(now) || lane.stalled(now)) && !unread(id) {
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

    /// Links that have been silent past their dead-channel timeout, or have
    /// confirmed nothing for the longest any timeout may be.
    pub fn dead(&self, now: u64) -> Vec<LinkId> {
        let dead = |(_, l): &(&LinkId, &Lane)| {
            let stuck = !l.inflight.is_empty() && now.saturating_sub(l.progress_at) > MAX_TIMEOUT.max(l.timeout_ns());
            now.saturating_sub(l.last_rx) > l.timeout_ns() || stuck
        };
        self.lanes.iter().filter(dead).map(|(id, _)| *id).collect()
    }
}
