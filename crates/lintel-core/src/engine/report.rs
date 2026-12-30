//! The timer's work: silent links, throughput, key age and leases, and the
//! clipboard, which is not a transfer.

use lintel_proto::TransportChannel;
use lintel_proto::message::caps;

use super::actor::Actor;
use crate::clip;
use crate::events::{Direction, Event};

/// One link's last report.
#[derive(Default)]
pub(super) struct Meter {
    sent: u64,
    received: u64,
    /// Engine time of the last byte in each direction.
    sent_at: u64,
    received_at: u64,
}

impl Actor {
    pub(super) fn bytes_moved(&mut self) {
        self.lively_at = self.now();
    }

    pub(super) fn liveness(&mut self, now: u64) {
        let ports = &self.ports;
        let unread = |link| ports.get(&link).is_some_and(|p| p.unread());
        // What a silent link was asked to carry goes out on a healthy one too.
        let lost = self.sched.mark_silent(now, unread) && self.sched.any_healthy();
        if lost || self.resend_due {
            self.resend_soon();
        }
        for link in self.sched.dead(now) {
            // Judge silence only when nothing of it is waiting to be read.
            if self.ports.get(&link).is_some_and(|p| !p.unread()) {
                self.down(link, false);
            }
        }
    }

    /// Acknowledged bytes per link and direction since the last report
    /// `elapsed` ago: ours by the peer's `ACK(1)`, theirs once stored.
    pub(super) fn report(&mut self, elapsed: u64) {
        let now = self.now();
        let per_sec = |bytes: u64| {
            let rate = u128::from(bytes) * 1_000_000_000 / u128::from(elapsed.max(1));
            rate as u64
        };
        let mut rows = Vec::new();
        for (&link, port) in &mut self.ports {
            let quiet = port.kind.quiet_ns();
            let m = &mut port.meter;
            let sent = self.sched.delivered(link);
            let received = port.credit.received();
            let new_sent = sent - std::mem::replace(&mut m.sent, sent);
            let new_received = received - std::mem::replace(&mut m.received, received);
            if new_sent > 0 {
                m.sent_at = now;
            }
            if new_received > 0 {
                m.received_at = now;
            }
            let idle = |at: u64| at == 0 || now.saturating_sub(at) >= quiet;
            let mut row = |direction, bytes, total, at| {
                rows.push((link, port.kind, direction, per_sec(bytes), total, idle(at)));
            };
            // A link that has carried both ways reports the way that moves, or
            // moved last: a zero for the other one would hide its speed.
            let both = !idle(m.sent_at) && !idle(m.received_at);
            let sends = received == 0 || (sent > 0 && m.sent_at >= m.received_at);
            if both || sends {
                row(Direction::Send, new_sent, sent, m.sent_at);
            }
            if both || !sends {
                row(Direction::Receive, new_received, received, m.received_at);
            }
        }
        let sum = |d: Direction| rows.iter().filter(|r| r.2 == d).map(|r| r.3).sum::<u64>();
        let sums = [sum(Direction::Send), sum(Direction::Receive)];
        for (link, channel, direction, bytes_per_sec, total, idle) in rows {
            let share = bytes_per_sec
                .saturating_mul(1000)
                .checked_div(sums[direction as usize])
                .unwrap_or(0);
            self.events.emit(Event::Throughput {
                link,
                channel,
                direction,
                bytes_per_sec,
                share_permille: share as u16,
                total,
                idle,
            });
        }
        self.upkeep();
    }

    /// What must go on while nothing moves: key age and folder leases.
    pub(super) fn upkeep(&mut self) {
        for (&link, port) in &mut self.ports {
            if port.rekey_due() {
                let channel = port.kind;
                self.events.emit(Event::RekeyNeeded { link, channel });
            }
        }
        // A transfer with a live link keeps its folders.
        if !self.ports.is_empty() {
            self.receiver.renew_leases();
        }
    }

    pub(super) fn send_clip(&mut self, kind: u8, bytes: &[u8]) {
        let Some(link) = self.best_port(None) else {
            return;
        };
        // An older peer takes this for an attack, and RFCOMM would carry it for
        // half a minute with everything else behind it.
        let roomy = |p: &super::links::Port| {
            p.peer_caps & caps::PICTURE != 0 && p.kind != TransportChannel::BluetoothRfcomm
        };
        if bytes.len() > clip::MAX_CLIP && !self.ports.get(&link).is_some_and(roomy) {
            return;
        }
        let chunk = self
            .ports
            .get(&link)
            .map_or(0, |p| p.kind.max_body().saturating_sub(5));
        self.clip_id = self.clip_id.wrapping_add(1).max(1);
        if let Ok(frames) = clip::split(self.clip_id, kind, bytes, chunk) {
            self.out.extend(frames.into_iter().map(|m| (Some(link), m)));
        }
    }
}

trait Quiet {
    fn quiet_ns(self) -> u64;
}

impl Quiet for TransportChannel {
    /// Silence after which a route stops counting as flowing.
    fn quiet_ns(self) -> u64 {
        match self {
            Self::BluetoothRfcomm => 2_000_000_000,
            _ => 500_000_000,
        }
    }
}
