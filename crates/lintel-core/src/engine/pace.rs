//! How often the engine wakes. While something goes on it ticks as before;
//! otherwise it sleeps until a link could next count as silent or dead.

use std::time::Duration;

use tokio::time::Instant;

use super::actor::Actor;

pub(super) const TICK: Duration = Duration::from_millis(20);
/// Longest sleep: key age and folder leases are looked at this often.
const LONGEST: Duration = Duration::from_secs(10);
/// How long things stay brisk after the last sign of work. Longer than a route
/// takes to be reported idle.
const LINGER_NS: u64 = 3_000_000_000;

impl Actor {
    /// Tells writers and the scheduler whether to hurry.
    pub(super) fn set_pace(&mut self) {
        let now = self.now();
        if !self.senders.is_empty() || self.receiver.in_progress() {
            self.lively_at = now;
        }
        let brisk = now.saturating_sub(self.lively_at) < LINGER_NS;
        let changed = self.brisk.send_if_modified(|old| std::mem::replace(old, brisk) != brisk);
        if changed && brisk {
            // Quiet peers are asked to answer, so that a link that died while
            // nothing moved is found as fast as before.
            self.sched.probe(now);
        }
    }

    /// The timer is needed every tick. With no link nothing is, except retries.
    pub(super) fn busy(&self) -> bool {
        let linked = !self.ports.is_empty();
        let lively = self.now().saturating_sub(self.lively_at) < LINGER_NS;
        self.events.backlogged()
            || self.receiver.retrying()
            || (linked && (lively || self.resend_due || self.sched.any_suspect()))
    }

    /// Never sooner than a tick after the last one, so a deadline that has
    /// passed cannot starve the inbound frames.
    pub(super) fn next_wake(&self, ticked_at: Instant) -> Instant {
        let soonest = ticked_at + TICK;
        if self.busy() {
            return soonest;
        }
        let epoch = Instant::from_std(self.epoch);
        let cap = ticked_at + LONGEST;
        let due = self.sched.next_due().map(|ns| epoch + Duration::from_nanos(ns));
        due.map_or(cap, |d| d.min(cap)).max(soonest)
    }
}
