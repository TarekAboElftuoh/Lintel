//! Moves queued frames to the links and hands data to writers that have room.

use lintel_proto::message::caps;

use super::actor::Actor;
use crate::session::LinkId;
use crate::wire::{Body, Message, ack};

impl Actor {
    /// A link that can carry `message` (any link if `None`): a healthy one
    /// first, then a fast one, then the one that answers soonest.
    pub(super) fn best_port(&self, message: Option<&Message>) -> Option<LinkId> {
        let cap = message.map_or(0, |m| match m.body {
            Body::Paths { .. } => caps::PATHS,
            Body::Cadence { .. } => caps::CADENCE,
            _ => 0,
        });
        let fits = |p: &super::links::Port| {
            (cap == 0 || p.peer_caps & cap != 0)
                && message.is_none_or(|m| m.encode(p.kind, &mut Vec::new()).is_ok())
        };
        let mut links: Vec<LinkId> = self.ports.keys().copied().collect();
        links.sort_by_key(|&id| self.sched.rank(id));
        links
            .into_iter()
            .find(|id| self.ports.get(id).is_some_and(fits))
    }

    /// An answer meant for a silent link takes another, if one is healthy. What
    /// counts bytes or time on that very link stays.
    fn reroute(&self, to: Option<LinkId>, body: &Body) -> Option<LinkId> {
        let stays = match body {
            Body::Credit { .. } | Body::Pong(_) | Body::Cadence { .. } => true,
            Body::Ack { status, .. } => *status == ack::STORED,
            _ => false,
        };
        to.filter(|&id| stays || !self.sched.is_suspect(id) || !self.sched.any_healthy())
    }

    /// Queued frames leave as control. With no link they are dropped: every
    /// one that matters is resent when a link comes up.
    fn flush_control(&mut self) {
        for port in self.ports.values_mut() {
            port.drain();
        }
        while !self.out.is_empty() {
            for (to, message) in std::mem::take(&mut self.out) {
                // `CREDIT`, `PONG` and `CADENCE` mean something on their own link only.
                let bound = matches!(
                    message.body,
                    Body::Credit { .. } | Body::Pong(_) | Body::Cadence { .. }
                );
                if bound && to.is_some_and(|id| !self.ports.contains_key(&id)) {
                    continue;
                }
                let cap = match message.body {
                    Body::Paths { .. } => caps::PATHS,
                    Body::Cadence { .. } => caps::CADENCE,
                    _ => 0,
                };
                let fits = |id: &LinkId| {
                    let port = self.ports.get(id);
                    port.is_some_and(|p| {
                        (cap == 0 || p.peer_caps & cap != 0)
                            && message.encode(p.kind, &mut Vec::new()).is_ok()
                    })
                };
                let to = self.reroute(to, &message.body);
                let Some(id) = to.filter(fits).or_else(|| self.best_port(Some(&message))) else {
                    self.undeliverable(&message);
                    continue;
                };
                if let Some(port) = self.ports.get_mut(&id)
                    && !port.push(message)
                {
                    self.down(id, false);
                }
            }
        }
    }

    /// A manifest path too long for RFCOMM, with nothing faster connected.
    fn undeliverable(&mut self, message: &Message) {
        if self.ports.is_empty() || !matches!(message.body, Body::Manifest(_)) {
            return;
        }
        if let Some(sender) = self.senders.get_mut(&message.transfer)
            && !sender.is_closed()
        {
            self.sched.cancel_transfer(message.transfer);
            sender.too_large(&mut self.out, &mut self.events);
        }
    }

    fn fill_data(&mut self) {
        let ids: Vec<LinkId> = self.ports.keys().copied().collect();
        let mut progressed = true;
        while progressed {
            progressed = false;
            for &link in &ids {
                let now = self.now();
                if !self.pacer.ready(now) {
                    return;
                }
                let Some(port) = self.ports.get(&link) else {
                    continue;
                };
                let data = port.data.clone();
                let Ok(permit) = data.try_reserve() else {
                    continue;
                };
                let Some(span) = self.sched.pull(link, now) else {
                    continue;
                };
                // A span that is not sent gives its credit back.
                let Some(sender) = self.senders.get_mut(&span.transfer) else {
                    self.sched.refund(link, span);
                    continue;
                };
                match sender.read_span(span) {
                    Ok(bytes) => {
                        self.pacer.spend(span.len, now);
                        self.bytes_moved();
                        let body = Body::Range(bytes);
                        permit.send(Message::new(span.transfer, span.file, span.offset, body));
                        progressed = true;
                    }
                    Err(e) => {
                        self.sched.refund(link, span);
                        sender.file_failed(span.file, e.0, &mut self.sched, &mut self.out);
                    }
                }
            }
        }
    }

    /// Grants withheld credit once its transfer is resumed or gone.
    fn release_withheld(&mut self) {
        let free: Vec<(u32, LinkId)> = self
            .withheld
            .keys()
            .filter(|k| !self.paused.contains(&k.0) || !self.receiver.is_active(k.0))
            .copied()
            .collect();
        for key in free {
            if let Some(data) = self.withheld.remove(&key) {
                self.release(key.1, data);
            }
        }
    }

    /// Forgets the pause of a transfer that is over.
    fn prune_paused(&mut self) {
        let (senders, receiver, sched) = (&self.senders, &self.receiver, &mut self.sched);
        self.paused.retain(|&id| {
            let live = senders.contains_key(&id) || receiver.is_active(id);
            if !live {
                sched.pause(id, false);
            }
            live
        });
    }

    pub(super) fn pump(&mut self) {
        // First: writers announce a faster rhythm ahead of the first `RANGE`.
        self.set_pace();
        let mut more = false;
        for sender in self.senders.values_mut() {
            more |= sender.poll(&mut self.sched, &mut self.out);
        }
        self.senders.retain(|_, s| !s.is_closed());
        self.prune_paused();
        self.release_withheld();
        self.flush_control();
        self.fill_data();
        self.flush_control();
        if more {
            self.wake.notify_one();
        }
    }
}
