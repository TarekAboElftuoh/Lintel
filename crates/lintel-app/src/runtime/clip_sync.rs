//! Copied text on its way to the phone, and the consent the core runs under.
//! The newest text waits in memory for a link, never on disk, and is wiped once
//! it was sent, replaced, too old, or no longer wanted.

use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::port::PortEvent;
use crate::runtime::actor::RuntimeActor;
use crate::runtime::clipboard::may_sync;

/// As on Android: older text is not something the user just copied.
const KEEP: Duration = Duration::from_secs(5 * 60);
/// A link that dies this soon after a send probably never carried it.
const SETTLE: Duration = Duration::from_secs(5);

pub(crate) struct HeldClip {
    /// The device chosen when it was copied. It goes to no other.
    to: Option<[u8; 32]>,
    kind: u8,
    bytes: Zeroizing<Vec<u8>>,
    copied: Instant,
    sent: Option<Instant>,
}

impl RuntimeActor {
    /// The chosen device. Before the window has reported a choice, the only
    /// connected one: it is what the window is about to choose.
    pub(crate) fn clip_peer(&self) -> Option<[u8; 32]> {
        // A browser that was let in for some files gets nothing that is copied here.
        if self.selected_key().is_some_and(|key| self.is_guest(&key)) { return None; }
        let mut linked = self.peers.iter().filter(|(key, p)| !p.routes.is_empty() && !self.is_guest(key));
        let only = || match (linked.next(), linked.next()) {
            (Some((key, _)), None) => Some(*key),
            _ => None,
        };
        self.selected_key().or_else(only)
    }

    /// Something was copied here. What may not be synced still replaces what waits.
    pub(crate) fn on_local_clip(&mut self, kind: u8, bytes: Zeroizing<Vec<u8>>) {
        self.held = None;
        if !self.store.prefs().clipboard || !may_sync(kind, &bytes) { return; }
        let to = self.clip_peer();
        // Several devices and no choice: nobody was meant.
        if to.is_none() && self.peers.values().any(|p| !p.routes.is_empty()) { return; }
        if to.is_some_and(|key| !self.clipboard.may_send(&key, kind, &bytes)) { return; }
        self.held = Some(HeldClip { to, kind, bytes, copied: Instant::now(), sent: None });
        self.flush_clip();
    }

    /// Sends what waits, once its device is connected.
    pub(crate) fn flush_clip(&mut self) {
        if !self.store.prefs().clipboard { self.held = None; }
        let Some(key) = self.clip_peer() else { return };
        let Some(peer) = self.peers.get(&key).filter(|p| !p.routes.is_empty()) else { return };
        let Some(held) = self.held.as_mut().filter(|h| h.sent.is_none()) else { return };
        if held.to.is_some_and(|to| to != key) || held.copied.elapsed() >= KEEP { return; }
        self.clipboard.sent(&key, &held.bytes);
        held.to = Some(key);
        held.sent = Some(Instant::now());
        let (engine, kind, bytes) = (peer.engine.clone(), held.kind, held.bytes.clone());
        tokio::spawn(async move { engine.send_clip(kind, bytes).await });
    }

    /// The last link to `key` went down: text just sent over it waits again.
    pub(crate) fn clip_link_lost(&mut self, key: &[u8; 32]) {
        if let Some(held) = self.held.as_mut().filter(|h| h.to == Some(*key)) { held.sent = None; }
    }

    pub(crate) fn forget_clip_for(&mut self, key: &[u8; 32]) {
        if self.held.as_ref().is_some_and(|h| h.to == Some(*key)) { self.held = None; }
    }

    pub(crate) fn expire_clip(&mut self) {
        let over = |h: &HeldClip| h.copied.elapsed() >= KEEP || h.sent.is_some_and(|at| at.elapsed() >= SETTLE);
        if self.held.as_ref().is_some_and(over) { self.held = None; }
    }

    /// Core takes or refuses `CLIP` for an engine's whole life, so another
    /// consent needs new engines. A new engine counts its clips from one again,
    /// and a phone that still knows the old group takes those for repeats: the
    /// group has to change with it. All peers share the group, so that waits
    /// until none is busy; the app's own check holds meanwhile. Returns whether
    /// any connection was let go.
    pub(crate) fn sync_consent(&mut self) -> bool {
        let consent = self.store.prefs().clipboard;
        self.regroup |= self.peers.iter().any(|(key, p)| p.clipboard != consent && !self.is_guest(key));
        if !self.regroup { return false; }
        let busy = |key: &[u8; 32], active: bool| active || self.offers.iter().any(|o| o.peer_key == *key);
        let idle: Vec<[u8; 32]> = self.peers.iter()
            // A guest has no clipboard to agree on, and could not come back.
            .filter(|(key, p)| !self.is_guest(key) && !busy(key, p.active_transfer.is_some())).map(|(&key, _)| key).collect();
        let all = idle.len() + self.guests.len() == self.peers.len();
        if all {
            if !self.ctx.regroup() { return false; }
            self.regroup = false;
            self.adopt_folder();
        }
        let mut dropped = false;
        for key in idle {
            if !all && self.peers[&key].clipboard == consent { continue; }
            let Some(handle) = self.peers.remove(&key) else { continue };
            dropped = true;
            for (channel, link) in handle.routes { self.model.apply(PortEvent::LinkDown { link, channel }); }
        }
        dropped
    }
}
