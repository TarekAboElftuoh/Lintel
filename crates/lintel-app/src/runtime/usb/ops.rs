//! What the actor asks of the cable, and what it shows of it.

use crate::Sheet;
use crate::port::Channel;
use crate::runtime::actor::RuntimeActor;

impl RuntimeActor {
    /// Tells the dialer who lacks a USB lane. With USB tethering on, the lane
    /// planner has the faster way, and the two must not replace each other.
    pub(crate) fn sync_cable(&mut self) {
        let Some(cable) = &self.cable else { return };
        let tethered = self.ifaces.iter().any(|i| i.channel == Channel::Usb);
        let has = |key: &[u8; 32]| self.peers.get(key).is_some_and(|p| p.routes.iter().any(|r| r.0 == Channel::Usb));
        let wanted: Vec<_> = self.store.peers().iter()
            .filter(|p| self.cable_due.contains(&p.static_key) || (!tethered && !has(&p.static_key)))
            .map(|p| (p.static_key, p.aes_hw))
            .collect();
        cable.wanted.send_if_modified(|old| {
            let changed = *old != wanted;
            *old = wanted;
            changed
        });
        let looking = self.active_sheet == Sheet::Connect;
        cable.looking.send_if_modified(|old| std::mem::replace(old, looking) != looking);
    }

    pub(crate) fn cable_plugged(&self) -> bool {
        self.cable.as_ref().is_some_and(|c| !c.phones.borrow().is_empty())
            || self.ifaces.iter().any(|i| i.channel == Channel::Usb)
    }

    /// Phones on the cable that can be paired now.
    pub(crate) fn cable_strangers(&self) -> Vec<[u8; 16]> {
        let here = |key: &[u8; 32]| self.peers.get(key).is_some_and(|p| !p.routes.is_empty());
        self.cable.as_ref().map(|c| c.strangers(here)).unwrap_or_default()
    }

    /// True if row `id` is a phone on the cable: then it is dialed here.
    pub(crate) fn pair_by_cable(&mut self, id: [u8; 16]) -> bool {
        let Some(stream) = self.cable.as_ref().and_then(|c| c.pairing_stream(&id)) else { return false };
        self.pair_over(async move { Ok(stream.await?) }, Channel::Usb, None);
        true
    }
}
