//! Leases, and transfers whose sender app restarted. Such a transfer may still
//! be resumed, but it must not block a new one.

use std::time::Instant;

use super::Receiver;
use crate::error::Code;
use crate::events::Events;
use crate::session::Outbox;

impl Receiver {
    /// The peer app restarted: nothing running is known to be wanted.
    pub fn orphan_all(&mut self) {
        for rx in self.active.values_mut() {
            rx.orphaned = true;
        }
    }

    /// Gives up every transfer the peer has not mentioned since its restart.
    /// True if that freed anything.
    pub(super) fn close_orphans(&mut self, events: &mut Events) -> bool {
        let ids: Vec<u32> = self
            .active
            .iter()
            .filter(|(_, rx)| rx.orphaned)
            .map(|(id, _)| *id)
            .collect();
        for &id in &ids {
            self.close(id, Some(Code::Cancelled as u16), events);
        }
        !ids.is_empty()
    }

    /// A lease may have expired while the peer was away and gone to another.
    /// A transfer that lost one ends as busy.
    pub fn reacquire_leases(&mut self, out: &mut Outbox, events: &mut Events) {
        let ids: Vec<u32> = self
            .active
            .iter()
            .filter(|(_, rx)| !rx.orphaned)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.reacquire(id, out, events);
        }
    }

    pub(super) fn reacquire(&mut self, id: u32, out: &mut Outbox, events: &mut Events) -> bool {
        let owner = self.lease_owner(id);
        let Some(rx) = self.active.get(&id) else {
            return true;
        };
        let (root, now) = (self.inbox.root(), Instant::now());
        let held = rx
            .tops
            .iter()
            .all(|top| self.leases.acquire(root, top, owner, now));
        if !held {
            self.fail(id, Code::Busy, out, events);
        }
        held
    }

    pub fn renew_leases(&self) {
        for (&id, rx) in &self.active {
            if !rx.orphaned {
                self.leases.renew(self.lease_owner(id), Instant::now());
            }
        }
    }

    /// The sender cancelled everything.
    pub fn abort_all(&mut self, events: &mut Events) {
        let ids: Vec<u32> = self.active.keys().copied().collect();
        for id in ids {
            self.close(id, Some(Code::Cancelled as u16), events);
        }
    }
}
