//! Bonding and failover: links pull byte spans; a slow link takes one only if
//! that finishes sooner than leaving it to the faster links (protocol §8.3-4).
//! Every byte not yet acknowledged is queued or in flight on some link.

mod lane;
mod rescue;
mod state;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use lintel_proto::TransportChannel;

use crate::error::CoreError;
use crate::session::LinkId;
use lane::Lane;
use rescue::Copies;

/// A byte range of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub transfer: u32,
    pub file: u32,
    pub offset: u64,
    pub len: u64,
}

/// Queued spans beyond which a confirmation may no longer split one.
const MAX_PENDING: usize = 4096;

impl Span {
    /// `other` lies wholly inside `self`.
    fn covers(self, other: Span) -> bool {
        (self.transfer, self.file) == (other.transfer, other.file)
            && self.offset <= other.offset
            && other.offset.saturating_add(other.len) <= self.offset.saturating_add(self.len)
    }

    /// What is left of `self` after taking `other` out: nothing, one or two
    /// pieces. Allocates nothing; every `ACK` runs this over every queued span.
    fn minus(self, other: Span) -> impl Iterator<Item = Span> {
        let end = self.offset.saturating_add(self.len);
        let gone = other.offset.saturating_add(other.len);
        let apart = (self.transfer, self.file) != (other.transfer, other.file)
            || other.len == 0
            || other.offset >= end
            || gone <= self.offset;
        let parts = if apart {
            [Some(self), None]
        } else {
            let head = (other.offset > self.offset).then(|| Span {
                len: other.offset - self.offset,
                ..self
            });
            let tail = (gone < end).then(|| Span {
                offset: gone,
                len: end - gone,
                ..self
            });
            [head, tail]
        };
        parts.into_iter().flatten()
    }
}

#[derive(Default)]
pub struct Scheduler {
    pending: VecDeque<Span>,
    lanes: BTreeMap<LinkId, Lane>,
    paused: HashSet<u32>,
    copies: HashMap<u32, Copies>,
    now: u64,
}

impl Scheduler {
    /// Latest engine time in nanoseconds.
    pub fn set_clock(&mut self, now: u64) {
        self.now = now;
    }

    pub fn clock(&self) -> u64 {
        self.now
    }

    pub fn add_link(&mut self, link: LinkId, kind: TransportChannel, now: u64) {
        self.lanes.insert(link, Lane::new(kind, now));
    }

    /// Requeues what the link had not acknowledged and no other link carries;
    /// returns the bytes.
    pub fn remove_link(&mut self, link: LinkId) -> u64 {
        let Some(lane) = self.lanes.remove(&link) else {
            return 0;
        };
        let mut requeued = 0;
        let held = self.held(|_, _| true);
        for sent in lane.inflight.iter().rev() {
            for span in rescue::not_held(&held, sent.span).into_iter().rev() {
                requeued += span.len;
                self.pending.push_front(span);
            }
        }
        requeued
    }

    pub fn push(&mut self, span: Span) {
        if span.len > 0 {
            let unique = &mut self.copies.entry(span.transfer).or_default().unique;
            *unique = unique.saturating_add(span.len);
            self.pending.push_back(span);
        }
    }

    pub fn push_front(&mut self, span: Span) {
        if span.len > 0 {
            self.pending.push_front(span);
        }
    }

    /// Forgets a span that no longer needs sending.
    pub fn cancel(&mut self, gone: Span) {
        self.cancel_pending(gone);
        for lane in self.lanes.values_mut() {
            lane.cancel(gone);
        }
    }

    /// True if anything queued was taken out.
    fn cancel_pending(&mut self, gone: Span) -> bool {
        let mut room = MAX_PENDING.saturating_sub(self.pending.len());
        let mut hit = false;
        let mut left = VecDeque::with_capacity(self.pending.len());
        for span in self.pending.drain(..) {
            hit |= lane::cut(span, gone, &mut room, |s| left.push_back(s));
        }
        self.pending = left;
        hit
    }

    /// A paused transfer's spans wait; others pass them.
    pub fn pause(&mut self, transfer: u32, on: bool) {
        if on {
            self.paused.insert(transfer);
        } else {
            self.paused.remove(&transfer);
        }
    }

    /// A pulled span was never sent: its credit is free again.
    pub fn refund(&mut self, link: LinkId, span: Span) {
        if let Some(lane) = self.lanes.get_mut(&link) {
            lane.credit.refund(span.len);
            lane.cancel(span);
        }
    }

    /// Bytes `ACK(1)` has confirmed over this link.
    pub fn delivered(&self, link: LinkId) -> u64 {
        self.lanes.get(&link).map_or(0, |l| l.delivered)
    }

    pub fn cancel_transfer(&mut self, transfer: u32) {
        self.paused.remove(&transfer);
        self.copies.remove(&transfer);
        self.pending.retain(|s| s.transfer != transfer);
        for lane in self.lanes.values_mut() {
            lane.inflight.retain(|s| s.span.transfer != transfer);
            lane.inflight_bytes = lane.inflight.iter().map(|s| s.span.len).sum();
        }
    }

    /// `ACK(1)` from `link`: the span is stored. Only that link learns from it;
    /// another copy of the span is just no longer needed. False if it confirmed
    /// nothing that was queued or in flight.
    pub fn acked(&mut self, link: LinkId, span: Span, now: u64) -> bool {
        let mut hit = false;
        for (&id, lane) in &mut self.lanes {
            hit |= if id == link {
                lane.acked(span, now)
            } else {
                lane.cancel(span)
            };
        }
        self.cancel_pending(span) | hit
    }

    /// `ACK(3)`: the link that asked carried bad or lost data.
    pub fn back_off(&mut self, link: LinkId) {
        if let Some(lane) = self.lanes.get_mut(&link) {
            lane.congestion.back_off();
        }
    }

    pub fn grant(&mut self, link: LinkId, granted: u64) -> Result<(), CoreError> {
        match self.lanes.get_mut(&link) {
            Some(lane) => lane.credit.grant(granted),
            None => Ok(()),
        }
    }

    /// The next span `link` should carry, already marked as in flight on it.
    pub fn pull(&mut self, link: LinkId, now: u64) -> Option<Span> {
        let lane = self.lanes.get(&link)?;
        // RFCOMM carries control only while a faster link is healthy (§8.3).
        if lane.suspect || (lane.is_rfcomm() && self.fast_link_up()) {
            return None;
        }
        let next = |s: &Span| !self.paused.contains(&s.transfer);
        let Some(at) = self.pending.iter().position(next) else {
            if let Some(lane) = self.lanes.get_mut(&link) {
                lane.starved |= lane.fits(1).is_some();
            }
            return self.rescue(link, now);
        };
        let front = *self.pending.get(at)?;
        let len = lane.fits(front.len)?;
        if !self.worth_it(lane, len) {
            return None;
        }
        let span = Span { len, ..front };
        if len == front.len {
            self.pending.remove(at);
        } else {
            let first = self.pending.get_mut(at)?;
            first.offset += len;
            first.len -= len;
        }
        self.lanes.get_mut(&link)?.carry(span, now);
        Some(span)
    }
}

#[cfg(test)]
mod sim;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_attack;
#[cfg(test)]
mod tests_sim;
