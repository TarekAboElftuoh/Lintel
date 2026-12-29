//! Moves queued frames to the links and hands data to writers that have room.

use lintel_proto::TransportChannel;

use super::actor::Actor;
use crate::session::LinkId;
use crate::wire::{Body, Message};

impl Actor {
    /// A link that can carry `message` (any link if `None`): a fast one first.
    pub(super) fn best_port(&self, message: Option<&Message>) -> Option<LinkId> {
        let fits = |k| message.is_none_or(|m| m.encode(k, &mut Vec::new()).is_ok());
        let fast = |k| k != TransportChannel::BluetoothRfcomm;
        let mut able = self.ports.iter().filter(|(_, p)| fits(p.kind));
        let first = able.next()?;
        let better = std::iter::once(first)
            .chain(able)
            .find(|(_, p)| fast(p.kind));
        Some(*better.unwrap_or(first).0)
    }

    /// Queued frames leave as control. With no link they are dropped: every
    /// one that matters is resent when a link comes up.
    fn flush_control(&mut self) {
        for port in self.ports.values_mut() {
            port.drain();
        }
        while !self.out.is_empty() {
            for (to, message) in std::mem::take(&mut self.out) {
                // `CREDIT` and `PONG` mean something on their own link only.
                let bound = matches!(message.body, Body::Credit { .. } | Body::Pong(_));
                if bound && to.is_some_and(|id| !self.ports.contains_key(&id)) {
                    continue;
                }
                let fits = |id: &LinkId| {
                    let port = self.ports.get(id);
                    port.is_some_and(|p| message.encode(p.kind, &mut Vec::new()).is_ok())
                };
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
