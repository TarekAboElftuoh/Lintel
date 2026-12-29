//! A virtual clock, links with a rate, a delay, stalls and an end, and a
//! receiver that keeps what arrives. Same seed, same run.

mod parts;

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::*;
use crate::pacer::RecvCredit;
use crate::session::Ranges;
pub use parts::{Link, Report};

pub const MS: u64 = 1_000_000;
const TICK: u64 = 20 * MS;

enum What {
    Tick,
    Join,
    /// The peer's keepalive is due, and reaches us.
    Beat,
    Alive,
    Data(Span),
    Ack(Span, Option<u64>),
}

struct State {
    link: Link,
    credit: RecvCredit,
    /// When the sender's side of the link is free again.
    free_at: u64,
    data_at: u64,
    back_at: u64,
    open: bool,
}

pub struct Sim {
    pub sched: Scheduler,
    size: u64,
    states: Vec<State>,
    queue: BinaryHeap<Reverse<(u64, u64, usize)>>,
    events: Vec<Option<(LinkId, What)>>,
    held: Ranges,
    acked: Ranges,
    report: Report,
}

impl Sim {
    /// Sends `size` bytes over `links` and checks that every one arrives.
    pub fn run(size: u64, links: &[Link]) -> Report {
        let state = |link: &Link| State {
            link: link.clone(),
            credit: RecvCredit::new(link.kind),
            free_at: 0,
            data_at: 0,
            back_at: 0,
            open: false,
        };
        let mut sim = Self {
            sched: Scheduler::default(),
            size,
            states: links.iter().map(state).collect(),
            queue: BinaryHeap::new(),
            events: Vec::new(),
            held: Ranges::default(),
            acked: Ranges::default(),
            report: Report::default(),
        };
        sim.sched.push(Span {
            transfer: 1,
            file: 0,
            offset: 0,
            len: size,
        });
        for (id, link) in links.iter().enumerate() {
            sim.at(link.joins, id as LinkId, What::Join);
        }
        sim.at(0, 0, What::Tick);
        while !sim.acked.covers(0, size) {
            let Some(Reverse((now, _, index))) = sim.queue.pop() else {
                panic!("nothing left to happen");
            };
            assert!(now < 3_600_000 * MS, "the transfer hangs");
            if let Some((link, what)) = sim.events[index].take() {
                sim.step(now, link, what);
            }
            sim.pump(now);
            sim.report.took = now;
        }
        assert!(sim.held.covers(0, size), "acknowledged but not there");
        sim.report.delivered = (0..links.len())
            .map(|id| sim.sched.delivered(id as LinkId))
            .collect();
        sim.report
    }

    fn at(&mut self, time: u64, link: LinkId, what: What) {
        let index = self.events.len();
        self.events.push(Some((link, what)));
        self.queue.push(Reverse((time, index as u64, index)));
    }

    /// Something the peer sends at `now` reaches us, after what it sent before.
    fn back(&mut self, now: u64, id: LinkId, what: What) {
        let s = &mut self.states[id as usize];
        if let Some(at) = s.link.moves(now + s.link.delay) {
            s.back_at = s.back_at.max(at);
            let at = s.back_at;
            self.at(at, id, what);
        }
    }

    fn step(&mut self, now: u64, id: LinkId, what: What) {
        if let What::Tick = what {
            self.tick(now);
            return self.at(now + TICK, 0, What::Tick);
        }
        let s = &mut self.states[id as usize];
        if let What::Join = what {
            s.open = true;
            (s.free_at, s.data_at, s.back_at) = (now, now, now);
            let granted = s.credit.granted();
            self.sched.add_link(id, s.link.kind, now);
            self.sched.grant(id, granted).unwrap();
            return self.at(now, id, What::Beat);
        }
        if !s.open {
            return;
        }
        match what {
            What::Data(span) => {
                s.credit.consume(span.len).expect("more than was granted");
                let grant = s.credit.release(span.len);
                let new = self.held.gaps(span.offset, span.len);
                self.report.twice += span.len - new.iter().map(|g| g.1).sum::<u64>();
                self.held.insert(span.offset, span.len);
                self.back(now, id, What::Ack(span, grant));
            }
            What::Ack(span, grant) => {
                self.sched.heard(id, now);
                self.sched.acked(id, span, now);
                if let Some(granted) = grant {
                    self.sched.grant(id, granted).unwrap();
                }
                let new = self.acked.gaps(span.offset, span.len);
                let new = new.iter().map(|g| g.1).sum();
                self.acked.insert(span.offset, span.len);
                if new > 0 {
                    self.report.progress.push((now, new));
                }
            }
            What::Beat => {
                let every = if s.link.kind == TransportChannel::BluetoothRfcomm {
                    1_000
                } else {
                    100
                };
                self.back(now, id, What::Alive);
                self.at(now + every * MS, id, What::Beat);
            }
            _ => {
                self.sched.heard(id, now);
            }
        }
    }

    fn tick(&mut self, now: u64) {
        self.sched.mark_silent(now, |_| false);
        for id in self.sched.dead(now) {
            self.states[id as usize].open = false;
            self.report.closed.push(id);
            self.sched.remove_link(id);
            self.check();
        }
    }

    /// Every byte without an `ACK(1)` is queued or in flight.
    fn check(&self) {
        let mut known = self.acked.clone();
        let flying = self.sched.lanes.values().flat_map(|l| &l.inflight);
        for s in self.sched.pending.iter().chain(flying.map(|s| &s.span)) {
            known.insert(s.offset, s.len);
        }
        assert!(known.covers(0, self.size), "bytes were forgotten");
    }

    fn pump(&mut self, now: u64) {
        for id in 0..self.states.len() as LinkId {
            loop {
                let s = &self.states[id as usize];
                // Four units in the engine's queue and a little in the socket.
                let body = (s.link.kind.max_body() as u64).min(crate::pacer::UNIT);
                let hold = 5 * body * 1_000 * MS / s.link.rate;
                if !s.open || s.free_at > now + hold {
                    break;
                }
                let Some(span) = self.sched.pull(id, now) else {
                    break;
                };
                let s = &mut self.states[id as usize];
                let start = s.free_at.max(now);
                let sends = s.link.moves(start).filter(|_| start < s.link.mute);
                let done = sends.and_then(|t| {
                    let sent = t + span.len * 1_000 * MS / s.link.rate;
                    s.free_at = sent;
                    s.link.moves(sent + s.link.delay)
                });
                match done {
                    Some(at) => {
                        s.data_at = s.data_at.max(at);
                        let at = s.data_at;
                        self.at(at, id, What::Data(span));
                    }
                    // Swallowed; nothing more fits behind it.
                    None => s.free_at = s.free_at.max(now) + hold,
                }
            }
        }
    }
}
