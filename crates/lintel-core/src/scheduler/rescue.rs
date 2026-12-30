//! With nothing left to hand out, an idle link copies bytes that are stuck on
//! a silent link or late on a slow one, so no link holds back the end of a
//! transfer. The receiver skips bytes it already has (protocol §8.5).

use std::collections::HashMap;

use super::lane::{Lane, SECOND};
use super::{Scheduler, Span};
use crate::session::{LinkId, Ranges};

/// Copies a transfer may always cost; beyond that, 1 % of it.
const FREE_COPIES: u64 = 4 << 20;
/// A link silent for this long has most likely lost its bytes, so sending them
/// again is no longer a copy that needs a budget.
const LOST: u64 = SECOND;
/// A slow link that finishes within this many seconds is left alone.
const SOON: f64 = 0.1;

/// Queued bytes below which RFCOMM leaves the work to a healthy fast link: it
/// would add nothing, and small files would wait for its long round trips.
pub(super) const BACKLOG: u64 = 8 << 20;

/// What one transfer has queued and copied.
#[derive(Default)]
pub(super) struct Copies {
    pub unique: u64,
    pub copied: u64,
}

impl Copies {
    fn allow(&self, len: u64) -> bool {
        self.copied.saturating_add(len) <= FREE_COPIES.max(self.unique / 100)
    }
}

/// What the chosen links have in flight, by file.
pub(super) type Held = HashMap<(u32, u32), Ranges>;

/// The parts of `span` that `held` does not have.
pub(super) fn not_held(held: &Held, span: Span) -> Vec<Span> {
    let Some(set) = held.get(&(span.transfer, span.file)) else {
        return vec![span];
    };
    let gaps = set.gaps(span.offset, span.len).into_iter();
    gaps.map(|(offset, len)| Span {
        offset,
        len,
        ..span
    })
    .collect()
}

impl Scheduler {
    /// Built once per search: one look per span in flight would be quadratic.
    pub(super) fn held(&self, counts: impl Fn(LinkId, &Lane) -> bool) -> Held {
        let mut held = Held::new();
        for (_, lane) in self.lanes.iter().filter(|(id, l)| counts(**id, l)) {
            for s in lane.inflight.iter().map(|s| s.span) {
                let set = held.entry((s.transfer, s.file)).or_default();
                set.insert(s.offset, s.len);
            }
        }
        held
    }

    /// A copy for the idle `link` to carry, marked as in flight on it too.
    pub(super) fn rescue(&mut self, link: LinkId, now: u64) -> Option<Span> {
        let (span, lost) = self.stuck(link, now).or_else(|| self.late(link, now))?;
        if !lost {
            let copied = &mut self.copies.entry(span.transfer).or_default().copied;
            *copied = copied.saturating_add(span.len);
        }
        self.lanes.get_mut(&link)?.carry(span, now);
        Some(span)
    }

    fn may_copy(&self, span: Span) -> bool {
        !self.paused.contains(&span.transfer)
            && self
                .copies
                .get(&span.transfer)
                .is_none_or(|c| c.allow(span.len))
    }

    /// The oldest bytes on a silent link that no healthy link carries, and
    /// whether they count as lost.
    fn stuck(&self, link: LinkId, now: u64) -> Option<(Span, bool)> {
        let me = self.lanes.get(&link)?;
        let mut healthy = None;
        for lane in self.lanes.values().filter(|l| l.suspect) {
            // Counted from the last confirmed bytes: a link that only pings has
            // lost these just the same.
            let lost = now.saturating_sub(lane.progress_at) > LOST;
            for sent in &lane.inflight {
                let held = healthy.get_or_insert_with(|| self.held(|_, l| !l.suspect));
                let Some(&gap) = not_held(held, sent.span).first() else {
                    continue;
                };
                let len = me.fits(gap.len)?;
                let span = Span { len, ..gap };
                if self.may_copy(span) || (lost && !self.paused.contains(&span.transfer)) {
                    return Some((span, lost));
                }
            }
        }
        None
    }

    /// The last bytes in the queue of a healthy but slow link, if `link` would
    /// be done in under half the time. The slow link works from the other end.
    fn late(&self, link: LinkId, now: u64) -> Option<(Span, bool)> {
        let me = self.lanes.get(&link)?;
        for (&owner, lane) in &self.lanes {
            if owner == link || lane.suspect {
                continue;
            }
            let mut ahead = lane.inflight_bytes;
            // A rate from before a stall promises too much: a queue far older
            // than it explains is late whatever the rate says.
            let overdue = lane.inflight.front().is_some_and(|s| {
                let age = now.saturating_sub(s.at) as f64 / SECOND as f64;
                age > 1.0 && age > 4.0 * ahead as f64 / lane.rate
            });
            let mut held = None;
            for sent in lane.inflight.iter().rev() {
                let mine = (me.inflight_bytes + sent.span.len) as f64 / me.rate
                    + me.srtt as f64 / SECOND as f64;
                if !overdue && ahead as f64 / lane.rate <= SOON.max(2.0 * mine) {
                    break;
                }
                ahead -= sent.span.len;
                let held = held.get_or_insert_with(|| self.held(|id, _| id != owner));
                let Some(&gap) = not_held(held, sent.span).first() else {
                    continue;
                };
                let len = me.fits(gap.len)?;
                let span = Span { len, ..gap };
                if self.may_copy(span) {
                    return Some((span, false));
                }
            }
        }
        None
    }

    /// True if this link finishes `len` before the faster links would finish
    /// everything left. RFCOMM may measure faster than a fast link that had
    /// little to do, but it takes nothing off that link's hands.
    pub(super) fn worth_it(&self, lane: &Lane, len: u64) -> bool {
        let faster = self
            .lanes
            .values()
            .filter(|l| !l.suspect && !l.is_rfcomm() && l.rate > lane.rate)
            .filter(|l| l.credit.available() > 0 || l.inflight_bytes > 0);
        let (rate, queued) = faster.fold((0.0, 0u64), |(r, q), l| {
            (r + l.rate, q.saturating_add(l.inflight_bytes))
        });
        if rate == 0.0 {
            return true;
        }
        let mine = (lane.inflight_bytes + len) as f64 / lane.rate;
        mine < self.ready().saturating_add(queued) as f64 / rate
    }

    /// Bytes that wait for any link.
    fn ready(&self) -> u64 {
        let ready = self.pending.iter().filter(|s| !self.paused.contains(&s.transfer));
        ready.map(|s| s.len).sum()
    }

    /// RFCOMM adds its speed to healthy fast links only with much left to send.
    pub(super) fn may_help(&self, lane: &Lane) -> bool {
        !lane.is_rfcomm() || !self.fast_link_up() || self.ready() >= BACKLOG
    }
}
