//! Folds actor state into the snapshot the UI polls.

use std::net::IpAddr;
use std::time::Instant;

use crate::Sheet;
use crate::port::{
    Alert, Channel, DeviceId, LiveDevice, LiveOffer, LivePortal, LivePrefs, LiveSas, LiveTrayItem,
    LiveView,
};
use crate::raise;
use crate::runtime::nearby::one_each;
use crate::runtime::actor::{PeerHandle, RuntimeActor, TraySource};

/// Connected now, or in a transfer that waits for a route to come back.
fn in_reach(peer: &PeerHandle) -> bool {
    !peer.routes.is_empty() || peer.active_transfer.is_some()
}

impl RuntimeActor {
    /// Asks the UI to switch sheets once, however many snapshots follow.
    pub(crate) fn request_sheet(&mut self, sheet: Sheet) {
        self.active_sheet = sheet;
        if matches!(sheet, Sheet::Offer | Sheet::Sas) { raise::ask(raise::Call::Look); }
        self.sheet_request = Some(sheet);
        self.sheet_seq = self.sheet_seq.wrapping_add(1);
    }

    fn devices(&self) -> Vec<LiveDevice> {
        // A stored pairing alone is not a device in reach.
        let paired = self.store.peers().iter().filter_map(|p| {
            let handle = self.peers.get(&p.static_key).filter(|h| in_reach(h))?;
            Some(LiveDevice {
                id: DeviceId::Paired(p.static_key).encode(),
                label: p.name.clone(),
                channel: handle.routes.first().map_or(handle.channel, |r| r.0),
                paired: true,
                lanes: Channel::ALL.map(|c| handle.routes.iter().any(|r| r.0 == c)),
                guest: false,
            })
        });
        let guests = self.guests.iter().filter(|(key, _)| self.peers.get(*key).is_some_and(in_reach)).map(|(key, name)| LiveDevice {
            id: DeviceId::Paired(*key).encode(), label: name.clone(), channel: Channel::Wifi, paired: true,
            lanes: [true, false, false, false], guest: true,
        });
        let known = self.ctx.known_ips.lock().map(|k| k.clone()).unwrap_or_default();
        // Its beacon may come from an address it only told us about, as over a tether.
        let listed = |ip: &IpAddr| {
            known.get(ip).and_then(|key| self.peers.get(key)).is_some_and(in_reach)
                || self.peers.iter().any(|(key, p)| in_reach(p) && self.lanes.advertises(key, *ip))
        };
        let nearby = one_each(self.discovered.iter().filter(|d| !listed(&d.addr.ip()))).into_iter().map(|d| LiveDevice {
            id: DeviceId::Nearby(d.ephemeral_id).encode(),
            label: String::new(),
            channel: d.channel,
            paired: false,
            lanes: [false; 4],
            guest: false,
        });
        let cable = self.cable_strangers().into_iter().map(|id| LiveDevice {
            id: DeviceId::Nearby(id).encode(), label: String::new(), channel: Channel::Usb, paired: false, lanes: [false; 4], guest: false,
        });
        paired.chain(guests).chain(cable).chain(nearby).collect()
    }

    fn peer_name(&self, key: Option<[u8; 32]>) -> String {
        key.as_ref().and_then(|k| self.name_of(k)).unwrap_or_default().to_string()
    }

    pub(crate) fn publish(&mut self) {
        let now = Instant::now();
        let devices = self.devices();
        let selected_device = self.selected.as_ref().map(DeviceId::encode)
            .and_then(|id| devices.iter().position(|d| d.id == id));
        let tray: Vec<LiveTrayItem> = self.tray.iter().map(|t| match t {
            TraySource::File(_, n, b, folder) => LiveTrayItem { name: n.clone(), bytes: *b, folder: *folder },
            TraySource::Text(_, n, b) => LiveTrayItem { name: n.clone(), bytes: *b, folder: false },
        }).collect();
        let tray_total_bytes = tray.iter().map(|t| t.bytes).sum();
        let trusted = self.store.peers().iter().map(|p| (&p.static_key, &p.name)).chain(&self.guests)
            .map(|(key, name)| (DeviceId::Paired(*key).encode(), name.clone())).collect();
        let sas = self.sas.as_ref().map(|s| LiveSas {
            attempt_id: s.id,
            code: s.code.clone(),
            channel: s.channel,
            guest: s.guest,
            remaining_secs: s.deadline.saturating_duration_since(now).as_secs(),
            phase: s.phase,
            matched_name: self.peer_name(s.peer),
            peer_id: s.peer.map(|k| DeviceId::Paired(k).encode()).unwrap_or_default(),
        });
        let offer = self.offers.front().map(|o| LiveOffer {
            peer_key: o.peer_key,
            transfer_id: o.transfer,
            peer_name: self.peer_name(Some(o.peer_key)),
            title: o.title.clone(),
            entries: o.entries,
            bytes: o.bytes,
        });
        let ps = self.portal.snapshot();
        let prefs = self.store.prefs();
        let prefs = LivePrefs {
            trusted: prefs.trusted, background: prefs.background,
            clipboard: prefs.clipboard, skip: prefs.skip, arabic: prefs.arabic,
            folder: self.inbox.display().to_string(), custom_folder: prefs.folder.is_some(),
        };
        self.model.live = Some(LiveView {
            peer_name: self.peer_name(self.selected_key()),
            devices, trusted, selected_device, tray, tray_total_bytes, sas, offer, prefs,
            prefs_rev: 1,
            cable: self.cable_plugged(),
            no_wifi: self.no_wifi,
            qr_payload: self.qr_payload.clone(),
            qr_remaining_secs: self.qr_expires.map(|d| d.saturating_duration_since(now).as_secs()).unwrap_or(0),
            portal: LivePortal {
                active: ps.active, url: ps.url, fingerprint: ps.fingerprint,
                pending: ps.pending, remaining_secs: ps.remaining_secs, code: ps.code,
                connected: ps.connected, received: ps.received,
            },
            room: self.live_room(),
            browser: self.browser_only(),
            history: self.history.rows(self.store.peers()),
            choice: self.choice.clone(),
            sheet_seq: self.sheet_seq,
            open_sheet: self.sheet_request,
            alert: self.save_failed.then_some(Alert::SaveFailed),
        });
        if let Ok(mut guard) = self.shared.lock() { *guard = self.model.clone(); }
        (self.notify)();
    }
}
