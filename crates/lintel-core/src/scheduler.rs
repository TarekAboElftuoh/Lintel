//! Bonding and failover: links pull byte spans; a slow link takes one only if
//! that finishes sooner than leaving it to the faster links (protocol §8.3-4).

mod lane;

use std::collections::{BTreeMap, HashSet, VecDeque};

use lintel_proto::TransportChannel;

use crate::error::CoreError;
use crate::pacer::UNIT;
use crate::session::{LinkId, Ranges};
use lane::{Lane, Sent};

/// A byte range of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub transfer: u32,
    pub file: u32,
    pub offset: u64,
    pub len: u64,
}

impl Span {
    /// What is left of `self` after taking `other` out.
    fn minus(self, other: Span) -> impl Iterator<Item = Span> {
        let mut set = Ranges::default();
        if self.transfer == other.transfer && self.file == other.file {
            set.insert(other.offset, other.len);
        }
        set.gaps(self.offset, self.len)
            .into_iter()
            .map(move |(offset, len)| Span {
                offset,
                len,
                ..self
            })
    }
}

#[derive(Default)]
pub struct Scheduler {
    pending: VecDeque<Span>,
    lanes: BTreeMap<LinkId, Lane>,
    paused: HashSet<u32>,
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

    /// Requeues everything the link had not acknowledged; returns the bytes.
    pub fn remove_link(&mut self, link: LinkId) -> u64 {
        let Some(lane) = self.lanes.remove(&link) else {
            return 0;
        };
        for sent in lane.inflight.iter().rev() {
            self.pending.push_front(sent.span);
        }
        lane.inflight_bytes
    }

    pub fn push(&mut self, span: Span) {
        if span.len > 0 {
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
        self.pending = self.pending.drain(..).flat_map(|s| s.minus(gone)).collect();
        for lane in self.lanes.values_mut() {
            lane.cancel(gone);
        }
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
        self.pending.retain(|s| s.transfer != transfer);
        for lane in self.lanes.values_mut() {
            lane.inflight.retain(|s| s.span.transfer != transfer);
            lane.inflight_bytes = lane.inflight.iter().map(|s| s.span.len).sum();
        }
    }

    /// `ACK(1)`: the span is stored.
    pub fn acked(&mut self, span: Span, now: u64) {
        for lane in self.lanes.values_mut() {
            lane.acked(span, now);
        }
        self.pending = self.pending.drain(..).flat_map(|s| s.minus(span)).collect();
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

    pub fn heard(&mut self, link: LinkId, now: u64) {
        if let Some(lane) = self.lanes.get_mut(&link) {
            lane.last_rx = now;
        }
    }

    /// The next span `link` should carry, already marked as in flight on it.
    pub fn pull(&mut self, link: LinkId, now: u64) -> Option<Span> {
        let next = |s: &Span| !self.paused.contains(&s.transfer);
        let at = self.pending.iter().position(next)?;
        let front = *self.pending.get(at)?;
        let lane = self.lanes.get(&link)?;
        // RFCOMM carries control only while a faster link lives (§8.3).
        let rfcomm = TransportChannel::BluetoothRfcomm;
        if lane.kind == rfcomm && self.lanes.values().any(|l| l.kind != rfcomm) {
            return None;
        }
        let unit = UNIT.min(lane.kind.max_body() as u64);
        let len = front.len.min(unit).min(lane.credit.available());
        let room = lane.congestion.window().saturating_sub(lane.inflight_bytes);
        if len == 0 || (len > room && lane.inflight_bytes > 0) || !self.worth_it(lane, len) {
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
        let lane = self.lanes.get_mut(&link)?;
        if lane.inflight.is_empty() {
            lane.restart_window(now);
        }
        lane.credit.take(len);
        lane.inflight_bytes += len;
        lane.inflight.push_back(Sent { span, at: now });
        Some(span)
    }

    /// True if this link finishes `len` before the faster links would finish
    /// everything left.
    fn worth_it(&self, lane: &Lane, len: u64) -> bool {
        let faster = self
            .lanes
            .values()
            .filter(|l| l.rate > lane.rate && (l.credit.available() > 0 || l.inflight_bytes > 0));
        let (rate, queued) =
            faster.fold((0.0, 0u64), |(r, q), l| (r + l.rate, q + l.inflight_bytes));
        if rate == 0.0 {
            return true;
        }
        let ready = self
            .pending
            .iter()
            .filter(|s| !self.paused.contains(&s.transfer));
        let left: u64 = ready.map(|s| s.len).sum();
        let mine = (lane.inflight_bytes + len) as f64 / lane.rate;
        mine < (left + queued) as f64 / rate
    }

    /// Links that have been silent past their dead-channel timeout.
    pub fn dead(&self, now: u64) -> Vec<LinkId> {
        let dead = |(_, l): &(&LinkId, &Lane)| now.saturating_sub(l.last_rx) > l.timeout_ns();
        self.lanes.iter().filter(dead).map(|(id, _)| *id).collect()
    }
}

#[cfg(test)]
mod tests;
