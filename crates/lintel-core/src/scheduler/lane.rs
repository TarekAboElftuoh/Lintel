use std::collections::VecDeque;

use lintel_proto::TransportChannel;

use super::Span;
use crate::pacer::{Congestion, SendCredit, UNIT};

pub(super) const SECOND: u64 = 1_000_000_000;
/// Shortest interval that yields a throughput sample.
const SAMPLE_NS: u64 = 100_000_000;
/// Queueing delay over the best round trip that counts as congestion.
const QUEUE_DELAY_NS: u64 = 200_000_000;

/// Spans one link may have in flight: a full window is 128 whole units, so only
/// tiny credit grants or split confirmations ever come near.
pub(super) const MAX_SPANS: usize = 1024;
/// Longest round trip believed; a peer that sits on an `ACK` cannot claim more.
const MAX_RTT: u64 = 5 * SECOND;

/// Keeps what is left of `span` without `gone`. A cut through its middle makes
/// two entries of one and needs `room`; without it the span stays whole, which
/// costs a resend and loses nothing. True if anything was taken out.
pub(super) fn cut(span: Span, gone: Span, room: &mut usize, mut keep: impl FnMut(Span)) -> bool {
    let mut parts = span.minus(gone);
    let (first, second) = (parts.next(), parts.next());
    if second.is_some() {
        if *room == 0 {
            keep(span);
            return false;
        }
        *room -= 1;
    }
    let hit = second.is_some() || first != Some(span);
    first.into_iter().chain(second).for_each(keep);
    hit
}

pub(super) struct Sent {
    pub span: Span,
    pub at: u64,
}

pub(super) struct Lane {
    pub kind: TransportChannel,
    /// Bytes per second: a prior until measured.
    pub rate: f64,
    pub congestion: Congestion,
    pub credit: SendCredit,
    pub inflight: VecDeque<Sent>,
    pub inflight_bytes: u64,
    /// Total confirmed by `ACK(1)`.
    pub delivered: u64,
    pub last_rx: u64,
    /// Silent for too long: it gets no work, but stays open.
    pub suspect: bool,
    /// When the first of the bytes now in flight left.
    pub busy_from: u64,
    /// When bytes first went into flight, or this link last confirmed a whole
    /// span of them. A peer that only says `PING` does not move it.
    pub progress_at: u64,
    /// Spans sent before this say how long a stall was, not how fast the link is.
    pub trust_from: u64,
    pub srtt: u64,
    pub min_rtt: u64,
    last_back_off: u64,
    sample_from: u64,
    sample_bytes: u64,
    /// `rate` is no longer the prior.
    pub measured: bool,
    /// There was room and nothing to send: a low sample proves nothing.
    pub starved: bool,
    /// Peer-declared `CADENCE` silence ceiling in nanoseconds, if any.
    pub peer_cadence_ns: Option<u64>,
    /// When a quiet peer was last asked to show it is there.
    pub asked_at: Option<u64>,
}

impl Lane {
    pub fn new(kind: TransportChannel, now: u64) -> Self {
        let rate = match kind {
            TransportChannel::Usb => 40e6,
            TransportChannel::WifiLan => 30e6,
            TransportChannel::WifiDirect | TransportChannel::WebRtc => 25e6,
            TransportChannel::BluetoothRfcomm => 150e3,
        };
        Self {
            kind,
            rate,
            congestion: Congestion::new(kind),
            credit: SendCredit::default(),
            inflight: VecDeque::new(),
            inflight_bytes: 0,
            delivered: 0,
            last_rx: now,
            suspect: false,
            busy_from: now,
            progress_at: now,
            trust_from: 0,
            srtt: 0,
            min_rtt: u64::MAX,
            last_back_off: 0,
            sample_from: now,
            sample_bytes: 0,
            measured: false,
            starved: false,
            peer_cadence_ns: None,
            asked_at: None,
        }
    }

    pub fn restart_window(&mut self, now: u64) {
        self.sample_from = now;
        self.sample_bytes = 0;
        self.starved = false;
    }

    /// How much of `len` this link may take now.
    pub fn fits(&self, len: u64) -> Option<u64> {
        let unit = UNIT.min(self.kind.max_body() as u64);
        let len = len.min(unit).min(self.credit.available());
        let room = self.congestion.window().saturating_sub(self.inflight_bytes);
        let fits = len <= room || self.inflight_bytes == 0;
        (len > 0 && fits && self.inflight.len() < MAX_SPANS).then_some(len)
    }

    /// Marks `span` as in flight here.
    pub fn carry(&mut self, span: Span, now: u64) {
        if self.inflight.is_empty() {
            self.restart_window(now);
            self.busy_from = now;
            self.progress_at = now;
        }
        self.credit.take(span.len);
        self.inflight_bytes += span.len;
        self.inflight.push_back(Sent { span, at: now });
    }

    /// True if anything in flight was taken out.
    pub fn cancel(&mut self, gone: Span) -> bool {
        let mut room = MAX_SPANS.saturating_sub(self.inflight.len());
        let mut hit = false;
        let mut left = VecDeque::with_capacity(self.inflight.len());
        for Sent { span, at } in self.inflight.drain(..) {
            hit |= cut(span, gone, &mut room, |span| {
                left.push_back(Sent { span, at })
            });
        }
        self.inflight_bytes = left.iter().map(|s| s.span.len).sum();
        self.inflight = left;
        hit
    }

    /// Ends a SUSPECT spell.
    pub fn recover(&mut self, now: u64) {
        self.suspect = false;
        // A stall costs half the window, once. An idle link that was late to
        // say so (a phone asleep) keeps it.
        if !self.inflight.is_empty() {
            self.congestion.back_off();
        }
        self.trust_from = now;
        self.restart_window(now);
    }

    /// This link's own `ACK(1)`: what it says about the link, and the span.
    pub fn acked(&mut self, span: Span, now: u64) -> bool {
        // Only a whole span of ours proves this link still moves data.
        let mut stalled_since = None;
        if self.inflight.iter().any(|s| span.covers(s.span)) {
            if self.suspect {
                stalled_since = Some(self.progress_at);
                self.recover(now);
            }
            self.progress_at = now;
        }
        let same = |s: &Sent| s.span == span;
        let at = self.inflight.iter().find(|s| same(s)).map(|s| s.at);
        // Count only bytes that were really in flight, not forged or repeated.
        let before = self.inflight_bytes;
        let hit = self.cancel(span);
        let confirmed = before.saturating_sub(self.inflight_bytes);
        self.delivered = self.delivered.saturating_add(confirmed);
        // The bytes that end a spell say how slow it was. Without this a link
        // that slows down keeps its old rate, and stalls again at every ACK.
        if let Some(since) = stalled_since {
            let elapsed = now.saturating_sub(since).max(1);
            let sample = confirmed as f64 * SECOND as f64 / elapsed as f64;
            self.rate = (self.rate + sample) / 2.0;
            self.measured = true;
        }
        let Some(at) = at.filter(|&at| at >= self.trust_from) else {
            return hit;
        };
        let rtt = now.saturating_sub(at).min(MAX_RTT);
        self.srtt = if self.srtt == 0 {
            rtt
        } else {
            self.srtt.saturating_mul(7).saturating_add(rtt) / 8
        };
        self.min_rtt = self.min_rtt.min(rtt);
        if rtt <= self.min_rtt.saturating_add(QUEUE_DELAY_NS) {
            self.congestion.on_ack(span.len);
        } else if now.saturating_sub(self.last_back_off) >= self.srtt {
            // Once per round trip: the queue needs that long to react.
            self.congestion.back_off();
            self.last_back_off = now;
        }
        self.sample_bytes = self.sample_bytes.saturating_add(span.len);
        let elapsed = now.saturating_sub(self.sample_from);
        if elapsed >= SAMPLE_NS {
            let sample = self.sample_bytes as f64 * SECOND as f64 / elapsed as f64;
            if !self.starved || sample > self.rate {
                self.rate = if self.measured {
                    (self.rate + sample) / 2.0
                } else {
                    sample
                };
                self.measured = true;
            }
            self.restart_window(now);
        }
        hit
    }
}
