use std::collections::VecDeque;

use lintel_proto::TransportChannel;

use super::Span;
use crate::pacer::{Congestion, SendCredit};

const SECOND: u64 = 1_000_000_000;
/// Shortest interval that yields a throughput sample.
const SAMPLE_NS: u64 = 100_000_000;
/// Queueing delay over the best round trip that counts as congestion.
const QUEUE_DELAY_NS: u64 = 200_000_000;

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
    srtt: u64,
    min_rtt: u64,
    last_back_off: u64,
    sample_from: u64,
    sample_bytes: u64,
}

impl Lane {
    pub fn new(kind: TransportChannel, now: u64) -> Self {
        let rate = match kind {
            TransportChannel::Usb => 40e6,
            TransportChannel::WifiLan => 30e6,
            TransportChannel::WifiDirect => 25e6,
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
            srtt: 0,
            min_rtt: u64::MAX,
            last_back_off: 0,
            sample_from: now,
            sample_bytes: 0,
        }
    }

    pub fn restart_window(&mut self, now: u64) {
        self.sample_from = now;
        self.sample_bytes = 0;
    }

    pub fn cancel(&mut self, gone: Span) {
        let mut left = VecDeque::with_capacity(self.inflight.len());
        for sent in self.inflight.drain(..) {
            left.extend(sent.span.minus(gone).map(|span| Sent { span, at: sent.at }));
        }
        self.inflight_bytes = left.iter().map(|s| s.span.len).sum();
        self.inflight = left;
    }

    pub fn acked(&mut self, span: Span, now: u64) {
        let same = |s: &Sent| s.span == span;
        let at = self.inflight.iter().find(|s| same(s)).map(|s| s.at);
        // Count only bytes that were really in flight, not forged or repeated.
        let before = self.inflight_bytes;
        self.cancel(span);
        self.delivered += before - self.inflight_bytes;
        let Some(at) = at else {
            return;
        };
        let rtt = now.saturating_sub(at);
        self.srtt = if self.srtt == 0 {
            rtt
        } else {
            (7 * self.srtt + rtt) / 8
        };
        self.min_rtt = self.min_rtt.min(rtt);
        if rtt <= self.min_rtt.saturating_add(QUEUE_DELAY_NS) {
            self.congestion.on_ack(span.len);
        } else if now.saturating_sub(self.last_back_off) >= self.srtt {
            // Once per round trip: the queue needs that long to react.
            self.congestion.back_off();
            self.last_back_off = now;
        }
        self.sample_bytes += span.len;
        let elapsed = now.saturating_sub(self.sample_from);
        if elapsed >= SAMPLE_NS {
            let sample = self.sample_bytes as f64 * SECOND as f64 / elapsed as f64;
            self.rate = (self.rate + sample) / 2.0;
            self.restart_window(now);
        }
    }

    /// `max(1 s, 4 x RTT, 4 x one record)`, at least 5 s on RFCOMM.
    pub fn timeout_ns(&self) -> u64 {
        let record = self.kind.max_plaintext() as f64 / self.rate.max(1.0);
        let floor = match self.kind {
            TransportChannel::BluetoothRfcomm => 5 * SECOND,
            _ => SECOND,
        };
        floor
            .max(4 * self.srtt)
            .max((4.0 * record * SECOND as f64) as u64)
    }
}
