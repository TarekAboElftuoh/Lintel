//! With nothing left to hand out, an idle link copies bytes that are stuck on
//! a silent link or late on a slow one, so no link holds back the end of a
//! transfer. The receiver skips bytes it already has (protocol §8.5).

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

/// What one transfer has queued and copied.
#[derive(Default)]
pub(super) struct Copies {
    pub unique: u64,
    pub copied: u64,
}

impl Copies {
    fn allow(&self, len: u64) -> bool {
        self.copied + len <= FREE_COPIES.max(self.unique / 100)
    }
}

impl Scheduler {
    /// The parts of `span` that no link chosen by `counts` has in flight.
    pub(super) fn not_held(&self, span: Span, counts: impl Fn(LinkId, &Lane) -> bool) -> Vec<Span> {
        let mut held = Ranges::default();
        for (_, lane) in self.lanes.iter().filter(|(id, l)| counts(**id, l)) {
            for s in lane.inflight.iter().map(|s| s.span) {
                if (s.transfer, s.file) == (span.transfer, span.file) {
                    held.insert(s.offset, s.len);
                }
            }
        }
        let gaps = held.gaps(span.offset, span.len).into_iter();
        gaps.map(|(offset, len)| Span {
            offset,
            len,
            ..span
        })
        .collect()
    }

    /// A copy for the idle `link` to carry, marked as in flight on it too.
    pub(super) fn rescue(&mut self, link: LinkId, now: u64) -> Option<Span> {
        let (span, lost) = self.stuck(link, now).or_else(|| self.late(link))?;
        if !lost {
            self.copies.entry(span.transfer).or_default().copied += span.len;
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
        for lane in self.lanes.values().filter(|l| l.suspect) {
            let lost = now.saturating_sub(lane.last_rx) > LOST;
            for sent in &lane.inflight {
                let free = self.not_held(sent.span, |_, l| !l.suspect);
                let Some(&gap) = free.first() else { continue };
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
    fn late(&self, link: LinkId) -> Option<(Span, bool)> {
        let me = self.lanes.get(&link)?;
        for (&owner, lane) in &self.lanes {
            if owner == link || lane.suspect {
                continue;
            }
            let mut ahead = lane.inflight_bytes;
            for sent in lane.inflight.iter().rev() {
                let mine = (me.inflight_bytes + sent.span.len) as f64 / me.rate
                    + me.srtt as f64 / SECOND as f64;
                if ahead as f64 / lane.rate <= SOON.max(2.0 * mine) {
                    break;
                }
                ahead -= sent.span.len;
                let free = self.not_held(sent.span, |id, _| id != owner);
                let Some(&gap) = free.first() else { continue };
                let len = me.fits(gap.len)?;
                let span = Span { len, ..gap };
                if self.may_copy(span) {
                    return Some((span, false));
                }
            }
        }
        None
    }
}
