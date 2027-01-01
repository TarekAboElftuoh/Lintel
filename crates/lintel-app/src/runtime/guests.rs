//! Browsers that were let in. A guest is known while it is connected and by this run only: it is
//! never stored, gets no clipboard and no address of this PC, and always has to ask.

use std::time::{Duration, Instant};

use crate::port::{Channel, PortEvent, State};
use crate::runtime::actor::RuntimeActor;

/// The page shows the same after as long (`QUIET_MS`).
const QUIET: Duration = Duration::from_secs(6);

impl RuntimeActor {
    pub(crate) fn is_guest(&self, key: &[u8; 32]) -> bool { self.guests.contains_key(key) }

    /// What a device is called: a stored one, or a guest.
    pub(crate) fn name_of(&self, key: &[u8; 32]) -> Option<&str> {
        self.guests.get(key).map(String::as_str).or_else(|| self.store.peer_name(key))
    }

    /// The Wi-Fi fibre carries a browser and nothing else, so it is called that: it may be mobile data.
    pub(crate) fn browser_only(&self) -> bool {
        let mut on = self.peers.iter().filter(|(_, p)| p.routes.iter().any(|r| r.0 == Channel::Wifi)).peekable();
        on.peek().is_some() && on.all(|(key, _)| self.is_guest(key))
    }

    /// Once a second: nothing moves while the phone shows another app, and it goes on by itself
    /// afterwards. The link is kept for that, so only the bytes tell. True if that changed.
    pub(crate) fn watch_guest(&mut self, now: Instant) -> bool {
        let (done, since) = self.moved;
        let running = matches!(self.model.state, State::Active | State::Stalled) && !self.model.paused;
        if !running || !self.browser_only() || done != self.model.done {
            self.moved = (self.model.done, now);
            let back = running && self.model.state == State::Stalled && self.browser_only();
            if back { self.model.state = State::Active; }
            return back;
        }
        let still = self.model.state == State::Active && now.duration_since(since) >= QUIET;
        if still { self.model.state = State::Stalled; }
        still
    }

    /// The page was closed, reloaded, or away for too long. It cannot come back as the same one.
    pub(crate) fn guest_left(&mut self, key: &[u8; 32]) {
        let gone = self.is_guest(key) && self.peers.get(key).is_none_or(|p| p.routes.is_empty());
        if gone { self.drop_guest(key); }
    }

    /// Ends the connection and forgets the guest. A transfer that ran has failed.
    pub(crate) fn drop_guest(&mut self, key: &[u8; 32]) {
        if self.guests.remove(key).is_none() { return; }
        self.offers.retain(|o| o.peer_key != *key);
        self.history.drop_all_running(key);
        if let Some(handle) = self.peers.remove(key) {
            for (channel, link) in handle.routes { self.model.apply(PortEvent::LinkDown { link, channel }); }
            if let Some(id) = handle.active_transfer {
                if matches!(self.model.state, State::Waiting | State::Active | State::Degraded | State::Stalled | State::Verifying) {
                    (self.model.state, self.model.paused, self.model.error) = (State::Failed, false, Some(0));
                }
                // Lets go of a half-received file. The last handle then stops the engine.
                tokio::spawn(async move { handle.engine.abort(id).await });
            }
        }
        if self.selected_key() == Some(*key) { self.selected = None; }
        if self.sas.as_ref().is_some_and(|s| s.peer == Some(*key)) { self.sas = None; }
    }
}
