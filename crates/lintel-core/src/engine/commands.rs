//! What the user asks for, and the links coming and going.

use std::sync::Arc;

use lintel_proto::message::caps;
use tokio::sync::mpsc;

use super::Command;
use super::actor::Actor;
use super::links::{Inbound, Port};
use crate::error::{Code, CoreError};
use crate::events::Event;
use crate::send::Sender;
use crate::session::{LinkId, error_frame};
use crate::transport::SecureLink;
use crate::wire::{Body, Message};

const MAX_ABORTED: usize = 64;
/// Shortest time between repeats asked for by a link going or coming back,
/// which a weak radio can do many times a second.
const RESEND_GAP_NS: u64 = 250_000_000;

impl Actor {
    pub(super) fn command(&mut self, command: Command, inbound: &mpsc::Sender<Inbound>) {
        match command {
            Command::AddLink(link, reply) => {
                let added = self.add_link(*link, inbound);
                let _ = reply.send(added);
            }
            Command::DropLink(link) => self.down(link, false),
            Command::Send(id, title, sources) => {
                // A reused id is offered afresh, not cancelled again.
                self.aborted.retain(|&a| a != id);
                let sender = Sender::new(id, title, sources);
                self.out.push((None, sender.offer()));
                self.senders.insert(id, sender);
                self.sched.probe(self.now());
            }
            Command::Accept(id, conflict) => {
                self.receiver
                    .accept(id, conflict, &mut self.out, &mut self.events);
                self.sched.probe(self.now());
            }
            Command::AcceptInto(id, sink) => {
                self.receiver
                    .accept_into(id, sink, &mut self.out, &mut self.events);
                self.sched.probe(self.now());
            }
            Command::Decline(id) => self.receiver.decline(id, &mut self.out, &mut self.events),
            Command::Abort(id) => self.abort(id),
            Command::Pause(id, true) => {
                self.paused.insert(id);
                self.sched.pause(id, true);
            }
            Command::Pause(id, false) => {
                self.paused.remove(&id);
                self.sched.pause(id, false);
            }
            Command::Clip(kind, bytes) => self.send_clip(kind, bytes),
            Command::SetPaths(paths) => {
                if let Some(msg) = self.paths.update_local(paths) {
                    self.send_to_cap(caps::PATHS, msg);
                }
            }
        }
    }

    /// Queues a capability-gated control frame on the best live link whose peer
    /// advertised `cap`. Never sends to a peer that lacks the bit.
    fn send_to_cap(&mut self, cap: u32, msg: Message) {
        let mut links: Vec<LinkId> = self
            .ports
            .iter()
            .filter(|(_, p)| p.peer_caps & cap != 0)
            .map(|(&id, _)| id)
            .collect();
        links.sort_by_key(|&id| self.sched.rank(id));
        if let Some(id) = links.first().copied() {
            self.out.push((Some(id), msg));
        }
    }

    fn add_link(
        &mut self,
        link: SecureLink,
        inbound: &mpsc::Sender<Inbound>,
    ) -> Result<LinkId, CoreError> {
        let (kind, group) = (link.writer.kind, link.peer.group_id);
        self.next_link += 1;
        let id = self.next_link;
        // A link asked for by `RekeyNeeded` replaces the old one either way.
        let rekey = self.ports.values().any(|p| p.kind == kind && p.rekeying());
        let fresh = self.group.is_new(group);
        let keep_own = lintel_crypto::handshake::keep_own_dial(&self.local, &self.peer);
        let dialed = link.initiator;
        let replaced = self
            .group
            .admit(group, kind, id, dialed, (keep_own, rekey))
            .ok_or(CoreError::Duplicate)?;
        if fresh {
            self.clip.reset();
            self.receiver.orphan_all();
            self.paths.reset_remote();
            for (&id, sender) in &mut self.senders {
                if sender.receiver_restarted(&mut self.events) {
                    self.sched.cancel_transfer(id);
                }
            }
        }
        for old in replaced {
            self.remove_port(old, false);
        }
        let (wake, brisk) = (Arc::clone(&self.wake), self.brisk.subscribe());
        let port = Port::open(id, link, inbound.clone(), wake, brisk);
        let (granted, peer_caps) = (port.credit.granted(), port.peer_caps);
        self.ports.insert(id, port);
        self.sched.add_link(id, kind, self.now());
        self.events.emit(Event::LinkUp {
            link: id,
            channel: kind,
        });
        self.out
            .push((Some(id), Message::bare(Body::Credit { granted })));
        if peer_caps & caps::PATHS != 0
            && let Some(msg) = self.paths.current()
        {
            self.out.push((Some(id), msg));
        }
        self.receiver
            .reacquire_leases(&mut self.out, &mut self.events);
        self.resend();
        // A new link starts brisk: its peer is busy saying what it holds.
        self.bytes_moved();
        Ok(id)
    }

    fn abort(&mut self, id: u32) {
        if id == 0 {
            return;
        }
        self.aborted.retain(|&a| a != id);
        if self.aborted.len() >= MAX_ABORTED {
            self.aborted.pop_front();
        }
        self.aborted.push_back(id);
        self.paused.remove(&id);
        match self.senders.get_mut(&id) {
            Some(sender) => {
                self.sched.cancel_transfer(id);
                sender.abort(&mut self.out, &mut self.events);
            }
            None => self.receiver.abort(id, &mut self.out, &mut self.events),
        }
    }

    /// The peer's `ABORT(0)`.
    pub(super) fn abort_all(&mut self) {
        self.receiver.abort_all(&mut self.events);
        for (id, mut sender) in std::mem::take(&mut self.senders) {
            self.sched.cancel_transfer(id);
            sender.abort(&mut self.out, &mut self.events);
        }
    }

    /// [`Self::resend`], at most once per gap. One asked for too early waits for
    /// a tick; none is lost.
    pub(super) fn resend_soon(&mut self) {
        let due = |at: u64| self.now().saturating_sub(at) >= RESEND_GAP_NS;
        if self.resent_at.is_none_or(due) {
            self.resend();
        } else {
            self.resend_due = true;
        }
    }

    /// Unanswered control frames go out again. At once where frames were lost:
    /// a link that closed or joined.
    pub(super) fn resend(&mut self) {
        self.resent_at = Some(self.now());
        self.resend_due = false;
        let code = Code::Cancelled as u16;
        for &id in &self.aborted {
            self.out
                .push((None, Message::new(id, 0, 0, Body::Abort { code })));
        }
        for sender in self.senders.values() {
            self.out
                .extend(sender.outstanding().into_iter().map(|m| (None, m)));
        }
        self.carry_clip();
    }

    pub(super) fn down(&mut self, link: LinkId, violation: bool) {
        if self.remove_port(link, violation) {
            self.resend();
        }
    }

    fn remove_port(&mut self, link: LinkId, violation: bool) -> bool {
        let Some(port) = self.ports.remove(&link) else {
            return false;
        };
        let channel = port.kind;
        if violation {
            port.close_after_flush(error_frame(0, 0, Code::Protocol));
        } else {
            port.kill();
        }
        self.group.remove(link);
        self.withheld.retain(|k, _| k.1 != link);
        let requeued = self.sched.remove_link(link);
        self.events.emit(Event::LinkDown {
            link,
            channel,
            requeued,
        });
        true
    }
}
